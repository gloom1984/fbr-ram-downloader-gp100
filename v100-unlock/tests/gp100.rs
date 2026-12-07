//! The GP100 side: Tesla P100 cards are surveyed and programmed site by
//! site, verified by their registers (no DRAM counters are known), capped at
//! NDIV 63, and gated behind `--gp100-live`. Whatever a simulated run does,
//! only the four unicast site coefficients are ever written — never the
//! broadcast window, never the GV100 multicast register.

mod common;

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::Duration;

use common::{never, notes, steps, Rig, OK, P100, P100S, V100};
use v100_unlock::bar0::{Access, Regs};
use v100_unlock::card::{model_for, Card};
use v100_unlock::clock::Clock;
use v100_unlock::error::Error;
use v100_unlock::outcome::{Kind, Outcome};
use v100_unlock::pll::survey;
use v100_unlock::protocol::{self, Line, HEADER};
use v100_unlock::regs::{Chip, Coeff};
use v100_unlock::run::{Goal, Unit};
use v100_unlock::sim::{Fault, SimCard, SimClock};
use v100_unlock::status::status;

/// Stock: MDIV 1, NDIV 53, PLDIV 1 — 715.5 MHz.
const STOCK: Coeff = Coeff(0x0001_3501);
/// The daily clock: NDIV 62 — 837 MHz.
const DAILY: Coeff = Coeff(0x0001_3E01);
/// The sprint clock and the ceiling: NDIV 63 — 850.5 MHz.
const SPRINT: Coeff = Coeff(0x0001_3F01);
/// The four unicast site coefficient registers, sites 2, 6, 10, 14.
const SITE_COEFFS: [u32; 4] = [0x90_9250, 0x91_9250, 0x92_9250, 0x93_9250];

#[test]
fn the_gp100_coefficients_decode_to_the_p100_ladder() {
    assert_eq!((STOCK.ndiv(), STOCK.mdiv(), STOCK.pldiv()), (53, 1, 1));
    let mhz = |coeff: Coeff| Chip::Gp100.mhz(coeff);
    assert!((mhz(STOCK) - 715.5).abs() < 1e-9, "{}", mhz(STOCK));
    assert!((mhz(DAILY) - 837.0).abs() < 1e-9);
    assert!((mhz(SPRINT) - 850.5).abs() < 1e-9);
    assert!((mhz(STOCK.with_ndiv(64)) - 864.0).abs() < 1e-9);
    // The GV100 formula would read the same register as 1431 MHz.
    assert!((STOCK.mhz() - 1431.0).abs() < 1e-9);
}

#[test]
fn both_p100_boards_are_known_and_ship_at_715_5_mhz() {
    for id in [P100, P100S] {
        let model = model_for(id).expect("a Tesla P100");
        assert_eq!(model.chip, Chip::Gp100);
        assert_eq!(model.stock_ndiv, 53);
    }
    assert_eq!(model_for(P100).unwrap().name, "Tesla P100-PCIE-16GB");
    assert_eq!(model_for(P100S).unwrap().name, "Tesla P100-SXM2-16GB");
}

#[test]
fn survey_reads_the_four_locked_sites() {
    let clock = SimClock::new();
    let sim = SimCard::p100(&clock);
    let regs = Regs::new(&sim, Access::ReadOnly, Chip::Gp100);
    assert_eq!(survey(&regs), Ok(STOCK));
    assert_eq!(regs.canary(), Ok(()));
    assert!(sim.writes().is_empty(), "a survey writes nothing");
}

#[test]
fn survey_refuses_sites_that_disagree_or_do_not_answer() {
    let clock = SimClock::new();
    let mixed = SimCard::new(&clock, P100, 53, Fault::Mixed);
    let dead = SimCard::new(&clock, P100, 53, Fault::DeadPartition);
    assert!(matches!(
        survey(&Regs::new(&mixed, Access::ReadOnly, Chip::Gp100)),
        Err(Error::Mixed { chip, .. }) if chip == Chip::Gp100
    ));
    // A GP100 has four sites, so its dead partition is one of those, not 5.
    assert!(matches!(
        survey(&Regs::new(&dead, Access::ReadOnly, Chip::Gp100)),
        Err(Error::Partition { index: 1, .. })
    ));
}

#[test]
fn the_canary_is_pmc_boot_0_130000a1() {
    let clock = SimClock::new();
    let other = SimCard::new(&clock, P100, 53, Fault::NotGv100);
    assert!(matches!(
        Regs::new(&other, Access::ReadOnly, Chip::Gp100).canary(),
        Err(Error::Canary { .. })
    ));
}

#[test]
fn the_broadcast_window_is_never_read_nor_written() {
    let clock = SimClock::new();
    let sim = SimCard::p100(&clock);
    let regs = Regs::new(&sim, Access::ReadWrite, Chip::Gp100);
    assert_eq!(regs.read(0x9A_1250), Err(Error::Forbidden(0x9A_1250)));
    assert_eq!(regs.write(0x9A_1248, 0), Err(Error::NoBroadcast(0x9A_1248)));
    assert!(sim.writes().is_empty());
    // Just outside the window the bus answers (with a PRI error: those
    // offsets are not this card's registers).
    assert!(regs.read(0x9A_0FFC).is_ok());
    assert!(regs.read(0x9A_2000).is_ok());
}

#[test]
fn apply_writes_the_four_unicast_coefficients_and_nothing_else() {
    let rig = Rig::p100s(1);
    let (outcome, lines) = rig.go(Goal::Daily, &never);
    assert_eq!(outcome.kind, Kind::Done, "{}", outcome.summary);
    assert_eq!(outcome.summary, "hbm 715.5 → 837.0 MHz (+17%) · 1 card");
    assert_eq!(rig.ndivs(), vec![62]);
    let writes = rig.sims[0].writes();
    assert_eq!(writes.len(), 4, "one write per site: {writes:?}");
    for (i, &(off, val)) in writes.iter().enumerate() {
        assert_eq!(off, SITE_COEFFS[i], "site {} written to {off:#X}", i);
        assert_eq!(val, DAILY.0);
    }
    // The receipt rests on the registers: no "metered" anywhere.
    let notes = notes(&lines);
    assert!(
        notes.contains(&"04:00.0 · Tesla P100-PCIE-16GB · 715.5 → 837.0 MHz · register-verified"),
        "{notes:?}"
    );
    assert!(!notes.iter().any(|n| n.contains("metered")), "{notes:?}");
    let verified = lines.iter().any(|line| match line {
        Line::Step { text, .. } => text == "04:00.0 · register-verified 837.0 MHz",
        _ => false,
    });
    assert!(verified, "{lines:?}");
}

#[test]
fn sprint_goes_to_850_5_mhz() {
    let rig = Rig::p100s(1);
    let (outcome, _) = rig.go(Goal::Sprint, &never);
    assert_eq!(outcome.kind, Kind::Done, "{}", outcome.summary);
    assert_eq!(outcome.summary, "hbm 715.5 → 850.5 MHz (+19%) · 1 card");
    assert_eq!(rig.ndivs(), vec![63]);
}

#[test]
fn restore_puts_the_stock_clock_back_through_all_four_sites() {
    let rig = Rig::new(&[(P100, 62, OK)]);
    let (outcome, _) = rig.go(Goal::Stock, &never);
    assert_eq!(outcome.kind, Kind::Done, "{}", outcome.summary);
    assert_eq!(outcome.summary, "hbm back to 715.5 MHz · 1 card");
    assert_eq!(rig.ndivs(), vec![53]);
    let writes = rig.sims[0].writes();
    assert_eq!(writes.len(), 4);
    assert!(writes
        .iter()
        .zip(&SITE_COEFFS)
        .all(|(&(off, _), site)| off == *site));
    assert!(writes.iter().all(|&(_, val)| val == STOCK.0));
}

#[test]
fn the_ceiling_refuses_64_and_up_with_the_reason() {
    let rig = Rig::p100s(1);
    let (outcome, _) = rig.go(Goal::Custom(64), &never);
    assert_eq!(outcome.kind, Kind::Refused, "{}", outcome.summary);
    assert!(
        outcome
            .summary
            .contains("above this card's ceiling of 63 (850.5 MHz)"),
        "{}",
        outcome.summary
    );
    assert!(
        outcome
            .summary
            .contains("864 MHz failed text-diff tests at a 1328 MHz core"),
        "{}",
        outcome.summary
    );
    assert_eq!(rig.write_count(), 0);
    // 63 is allowed and is the sprint clock.
    let (outcome, _) = Rig::p100s(1).go(Goal::Custom(63), &never);
    assert_eq!(outcome.kind, Kind::Done, "{}", outcome.summary);
}

#[test]
fn a_custom_ndiv_below_stock_is_refused() {
    let rig = Rig::p100s(1);
    let (outcome, _) = rig.go(Goal::Custom(52), &never);
    assert_eq!(outcome.kind, Kind::Refused, "{}", outcome.summary);
    assert!(
        outcome
            .summary
            .contains("below this card's stock 715.5 MHz"),
        "{}",
        outcome.summary
    );
    assert_eq!(rig.write_count(), 0);
}

#[test]
fn a_pll_that_will_not_lock_at_62_rolls_the_card_back() {
    let rig = Rig::new(&[(P100, 53, Fault::NoLockAbove(61))]);
    let (outcome, _) = rig.go(Goal::Daily, &never);
    assert_eq!(outcome.kind, Kind::RolledBack, "{}", outcome.summary);
    assert_eq!(rig.ndivs(), vec![53]);
    let writes = rig.sims[0].writes();
    assert_eq!(writes.len(), 8, "the overclock, then stock: {writes:?}");
    assert!(writes[..4].iter().all(|&(_, val)| val == DAILY.0));
    assert!(writes[4..].iter().all(|&(_, val)| val == STOCK.0));
}

#[test]
fn writes_that_change_nothing_are_caught_and_rolled_back() {
    let rig = Rig::new(&[(P100, 53, Fault::IgnoresWrites)]);
    let (outcome, _) = rig.go(Goal::Daily, &never);
    assert_eq!(outcome.kind, Kind::RolledBack, "{}", outcome.summary);
    assert_eq!(rig.ndivs(), vec![53]);
}

#[test]
fn a_hung_register_bus_leaves_the_card_unknown_and_never_written_again() {
    let rig = Rig::new(&[(P100, 53, Fault::HangOnWrite)]);
    let (outcome, _) = rig.go(Goal::Daily, &never);
    assert_eq!(outcome.kind, Kind::Unknown, "{}", outcome.summary);
    assert!(rig.sims[0].hung());
    assert_eq!(rig.sims[0].writes_while_hung(), 0);
}

#[test]
fn faults_the_survey_catches_refuse_before_any_write() {
    for fault in [
        Fault::Mixed,
        Fault::DeadPartition,
        Fault::NotGv100,
        Fault::OddDividers,
    ] {
        let rig = Rig::new(&[(P100, 53, fault)]);
        let (outcome, _) = rig.go(Goal::Daily, &never);
        assert_eq!(
            outcome.kind,
            Kind::Refused,
            "{fault:?}: {}",
            outcome.summary
        );
        assert_eq!(rig.write_count(), 0, "{fault:?}");
    }
}

#[test]
fn a_v100_and_a_p100_share_one_run() {
    let rig = Rig::new(&[(V100, 65, OK), (P100, 53, OK)]);
    let (outcome, lines) = rig.go(Goal::Daily, &never);
    assert_eq!(outcome.kind, Kind::Done, "{}", outcome.summary);
    assert_eq!(rig.ndivs(), vec![78, 62]);
    assert_eq!(outcome.summary, "hbm at target · 2 cards");
    let notes = notes(&lines);
    // The V100 is metered, the P100 is register-verified.
    assert!(notes.iter().any(|n| n.contains("metered")), "{notes:?}");
    assert!(
        notes.iter().any(|n| n.contains("register-verified")),
        "{notes:?}"
    );
}

#[test]
fn status_rests_on_the_registers_alone() {
    let clock = SimClock::new();
    let sim = SimCard::p100(&clock);
    let unit = Unit {
        card: Card {
            bdf: "0000:04:00.0".parse().unwrap(),
            model: model_for(P100).unwrap(),
        },
        regs: Regs::new(&sim, Access::ReadOnly, Chip::Gp100),
    };
    let (lines, all_ok) = status(&[unit], &clock);
    assert!(all_ok);
    assert_eq!(
        lines[0],
        "04:00.0 · Tesla P100-PCIE-16GB · 715.5 MHz (NDIV 53) · locked"
    );
    assert!(sim.writes().is_empty());
}

/// Run the binary. stdin is a pipe held open until it exits, so `--events`
/// is not cancelled at once.
fn v100_unlock(line: &str) -> (i32, String, String) {
    let mut child = Command::new(common::bin())
        .args(line.split_whitespace())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn v100-unlock");
    let held_open = child.stdin.take();
    let mut out = String::new();
    let mut err = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    let code = child.wait().unwrap().code().unwrap();
    drop(held_open);
    (code, out, err)
}

#[test]
fn the_gate_refuses_a_gp100_write_without_the_flag() {
    let (code, out, err) = v100_unlock("apply --simulate-p100 1");
    assert_eq!(code, 2, "{out}{err}");
    assert!(err.contains("--gp100-live"), "{err}");
    assert!(err.contains("nothing was changed"), "{err}");
    // So does restore, and so does a real run: the gate is about writes.
    let (code, _, err) = v100_unlock("restore --simulate-p100 1");
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("--gp100-live"), "{err}");
}

#[test]
fn the_flag_lets_a_simulated_p100_run() {
    let (code, out, _) = v100_unlock("apply --simulate-p100 1 --gp100-live");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.ends_with("done: hbm 715.5 → 837.0 MHz (+17%) · 1 card\n"),
        "{out}"
    );
    assert!(out.contains("register-verified"), "{out}");
}

#[test]
fn a_dry_run_of_a_p100_needs_no_flag() {
    let (code, out, _) = v100_unlock("apply --simulate-p100 2 --dry-run");
    assert_eq!(code, 0, "{out}");
    assert!(
        out.ends_with("dry run: hbm 715.5 → 837.0 MHz (+17%) · 2 cards · nothing written\n"),
        "{out}"
    );
}

#[test]
fn status_reads_a_simulated_p100_without_metering() {
    let (code, out, _) = v100_unlock("status --simulate-p100 1");
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        out.trim(),
        "04:00.0 · Tesla P100-PCIE-16GB · 715.5 MHz (NDIV 53) · locked"
    );
}

#[test]
fn the_two_simulations_are_one_choice() {
    let (code, _, err) = v100_unlock("apply --simulate 2 --simulate-p100 1");
    assert_eq!(code, 2);
    assert!(err.contains("give one simulation"), "{err}");
    let (code, _, err) = v100_unlock("apply --simulate-p100 1 --simulate 2");
    assert_eq!(code, 2);
    assert!(err.contains("give one simulation"), "{err}");
}

#[test]
fn events_mode_streams_a_parseable_p100_run() {
    let (code, out, _) = v100_unlock("apply --simulate-p100 2 --gp100-live --events");
    assert_eq!(code, 0, "{out}");
    let lines: Vec<Line> = out.lines().map(|l| protocol::parse(l).unwrap()).collect();
    assert_eq!(out.lines().next(), Some(HEADER));
    assert_eq!(
        out.lines().last(),
        Some("end ok hbm 715.5 → 837.0 MHz (+17%) · 2 cards")
    );
    assert!(
        lines
            .iter()
            .filter(|l| matches!(l, Line::Step { .. }))
            .count()
            >= 7,
        "{out}"
    );
}

// ---------------------------------------------------------------------------
// A mini chaos: GP100 cards at any start, with random faults and cancellation.
// Whatever happens, the hardware ends up where the outcome says, and only the
// four unicast site coefficients are ever written.

const GP100_RUNS: u64 = 200;
const GP100_DEVICES: [u16; 2] = [P100, P100S];

/// xorshift64*: small, deterministic, good enough to spread scenarios.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cancel {
    Never,
    AfterWrites(usize),
    AtTime(Duration),
}

#[derive(Debug)]
struct Scenario {
    specs: Vec<(u16, u8, Fault)>,
    goal: Goal,
    cancel: Cancel,
}

fn scenario(rng: &mut Rng) -> Scenario {
    let cards = 1 + rng.below(4) as usize;
    let wild = rng.below(3) == 0;
    let specs = (0..cards)
        .map(|_| {
            let device = rng.pick(&GP100_DEVICES);
            let start = rng.pick(&[53, 53, 62, 63]);
            (device, start, fault(rng, start, wild))
        })
        .collect();
    let custom = Goal::Custom(53 + rng.below(11) as u8);
    let goal = rng.pick(&[Goal::Daily, Goal::Sprint, custom, Goal::Stock]);
    let cancel = match rng.below(4) {
        0 => Cancel::AfterWrites(rng.below(2 * cards as u64 + 1) as usize),
        1 => Cancel::AtTime(Duration::from_micros(rng.below(300_000))),
        _ => Cancel::Never,
    };
    Scenario {
        specs,
        goal,
        cancel,
    }
}

fn fault(rng: &mut Rng, start: u8, wild: bool) -> Fault {
    if rng.below(10) < 8 {
        return Fault::Healthy;
    }
    let during_run = [
        Fault::NoLockAbove((53 + rng.below(12) as u8).max(start)),
        Fault::HangOnWrite,
        Fault::IgnoresWrites,
        Fault::LocksOnce,
    ];
    let at_survey = [
        Fault::Mixed,
        Fault::DeadPartition,
        Fault::NotGv100,
        Fault::OddDividers,
    ];
    if wild && rng.below(2) == 0 {
        rng.pick(&at_survey)
    } else {
        rng.pick(&during_run)
    }
}

/// A card that must stop the run before anything is written.
fn must_refuse(start: u8, fault: Fault, goal: Goal) -> bool {
    let below_stock = matches!(goal, Goal::Custom(ndiv) if ndiv < 53);
    !matches!(start, 53 | 62 | 63)
        || below_stock
        || matches!(
            fault,
            Fault::Mixed | Fault::DeadPartition | Fault::NotGv100 | Fault::OddDividers
        )
        || matches!(fault, Fault::NoLockAbove(max) if start > max)
}

fn target(goal: Goal) -> u8 {
    match goal {
        Goal::Daily => 62,
        Goal::Sprint => 63,
        Goal::Custom(ndiv) => ndiv,
        Goal::Stock => 53,
    }
}

/// A card the run could not put back: its bus hung, or — after eight writes,
/// four up and four back — it would not re-lock.
fn lost(s: &Scenario, rig: &Rig, i: usize) -> bool {
    let sim = &rig.sims[i];
    sim.hung() || (s.specs[i].2 == Fault::LocksOnce && sim.writes().len() >= 8)
}

#[test]
fn gp100_outcomes_match_the_hardware_they_leave() {
    let mut kinds = [0usize; 4];
    let runs = std::env::var("GP100_CHAOS_RUNS").map_or(GP100_RUNS, |n| {
        n.parse().expect("GP100_CHAOS_RUNS is a number")
    });
    for seed in 0..runs {
        let mut rng = Rng::new(seed);
        let s = scenario(&mut rng);
        let rig = Rig::new(&s.specs);
        let starts = rig.ndivs();
        let cancelled = || match s.cancel {
            Cancel::Never => false,
            Cancel::AfterWrites(n) => rig.write_count() >= n,
            Cancel::AtTime(t) => rig.clock.now() >= t,
        };
        let (outcome, lines) = rig.go(s.goal, &cancelled);
        let context = format!("gp100 seed {seed}: {s:?} -> {outcome:?}");
        check_writes(&rig, &context);
        check_hardware(&s, &rig, &starts, &outcome, &context);
        check_expectations(&s, &outcome, &context);
        check_lines(&lines, &outcome, &context);
        match outcome.kind {
            Kind::Done => kinds[0] += 1,
            Kind::Refused => kinds[1] += 1,
            Kind::RolledBack => kinds[2] += 1,
            Kind::Unknown => kinds[3] += 1,
            Kind::Dry => panic!("the chaos scenarios never dry-run"),
        }
    }
    // Every kind of ending must actually have been exercised.
    assert!(
        kinds.iter().all(|&n| n >= 5),
        "done/refused/rolled-back/unknown {kinds:?}"
    );
    println!("gp100 done/refused/rolled-back/unknown over {runs} runs: {kinds:?}");
}

/// Only the four unicast site coefficients are ever written, in groups of
/// four, and nothing is ever written into a hung register bus.
fn check_writes(rig: &Rig, context: &str) {
    for sim in &rig.sims {
        let writes = sim.writes();
        assert!(
            writes.iter().all(|&(off, _)| SITE_COEFFS.contains(&off)),
            "wrote outside the four unicast site coefficients: {context}"
        );
        assert_eq!(
            sim.writes_while_hung(),
            0,
            "wrote into a hung bus: {context}"
        );
        assert!(
            writes.len() % 4 == 0 || sim.hung(),
            "a GP100 programs in groups of four: {context}"
        );
    }
}

/// The cards are where the outcome says.
fn check_hardware(s: &Scenario, rig: &Rig, starts: &[u8], outcome: &Outcome, context: &str) {
    let ends = rig.ndivs();
    match outcome.kind {
        Kind::Done => {
            for &end in &ends {
                assert_eq!(end, target(s.goal), "{context}");
            }
        }
        Kind::Refused => {
            assert_eq!(rig.write_count(), 0, "{context}");
            assert_eq!(ends, starts, "{context}");
        }
        Kind::RolledBack => assert_eq!(ends, starts, "{context}"),
        Kind::Unknown => {
            assert!(
                (0..ends.len()).any(|i| lost(s, rig, i)),
                "unknown without a lost card: {context}"
            );
            for i in (0..ends.len()).filter(|&i| !lost(s, rig, i)) {
                assert_eq!(ends[i], starts[i], "healthy card not put back: {context}");
            }
        }
        Kind::Dry => panic!("the chaos scenarios never dry-run"),
    }
}

/// Setups with a known answer get it.
fn check_expectations(s: &Scenario, outcome: &Outcome, context: &str) {
    let refuse = s
        .specs
        .iter()
        .any(|&(_, start, f)| must_refuse(start, f, s.goal));
    if refuse {
        assert_eq!(outcome.kind, Kind::Refused, "{context}");
        return;
    }
    let benign = s.specs.iter().all(|&(_, _, f)| f == Fault::Healthy);
    if benign && s.cancel == Cancel::Never {
        assert_eq!(outcome.kind, Kind::Done, "{context}");
    }
}

/// Progress only moves forward within 0..=1, and no text carries a control
/// character that could drive a terminal.
fn check_lines(lines: &[Line], outcome: &Outcome, context: &str) {
    let progress = steps(lines);
    assert!(
        progress.windows(2).all(|w| w[0] <= w[1]),
        "{progress:?} {context}"
    );
    assert!(
        progress.iter().all(|p| (0.0..=1.0).contains(p)),
        "{context}"
    );
    let texts = lines.iter().filter_map(|line| match line {
        Line::Step { text, .. } | Line::Note(text) => Some(text.as_str()),
        _ => None,
    });
    for text in texts.chain([outcome.summary.as_str()]) {
        assert!(
            !text.is_empty() && !text.chars().any(char::is_control),
            "{text:?} {context}"
        );
    }
}
