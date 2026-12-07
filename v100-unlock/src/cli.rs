//! The command line.

use crate::card::{Bdf, GP100_MODELS, V100_MODELS};
use crate::regs::{REF_MHZ, STOCK_MDIV, STOCK_PLDIV};
use crate::run::{Goal, MAX_NDIV};

pub const USAGE: &str = "\
usage: v100-unlock <command> [options]

commands:
  status            show each card's memory clock (read-only)
  apply             raise the memory clock: V100 to 1053 MHz (+20%),
                    P100 to 837 MHz (+17%)
  apply --sprint    V100 to 1080 MHz (+23%), P100 to 850.5 MHz (+19%),
                    for short runs
  apply --ndiv N    set N directly (27 MHz × N / 2 steps), within each
                    card's limits; only the daily clocks are validated
  restore           put the stock memory clock back

options:
  --card BDF        only this card, e.g. 0000:08:00.0 (repeatable)
  --events          machine-readable progress; closing stdin cancels
  --simulate N      N simulated V100 cards: no hardware, no root
  --simulate-p100 N N simulated P100 cards: no hardware, no root
  --demo            a 4-card simulated V100 run: no hardware, no root
  --dry-run         survey and report, but write nothing
  --gp100-live      allow writing a P100's memory PLL: GP100 writes are
                    unverified on the stock driver and can hang the card
  -h, --help        this help

Every selected card changes, or none does. The change is live and volatile:
a reboot puts stock clocks back. --dry-run changes nothing.

exit status: 0 at target, 2 nothing changed, 3 put back,
             4 a card is in an unknown state (power-cycle the host)
";

/// Most simulated cards `--simulate` accepts.
pub const MAX_SIMULATED: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Status,
    Run(Goal),
    Help,
}

#[derive(Debug, PartialEq)]
pub struct Cli {
    pub command: Command,
    /// Cards to use; empty means every supported card.
    pub cards: Vec<Bdf>,
    pub events: bool,
    pub simulate: Option<usize>,
    /// The simulated cards are P100s (`--simulate-p100`).
    pub gp100_sim: bool,
    /// Writing a P100's memory PLL is allowed (`--gp100-live`).
    pub gp100_live: bool,
    /// Survey and report, but write nothing.
    pub dry_run: bool,
}

pub fn parse(args: &[String]) -> Result<Cli, String> {
    let mut rest = args.iter();
    let command = match rest.next().map(String::as_str) {
        Some("status") => Command::Status,
        Some("apply") => Command::Run(Goal::Daily),
        Some("restore") => Command::Run(Goal::Stock),
        Some("-h" | "--help" | "help") => Command::Help,
        Some(other) => return Err(format!("unknown command {other:?}")),
        None => return Err("missing command".into()),
    };
    let mut cli = Cli {
        command,
        cards: Vec::new(),
        events: false,
        simulate: None,
        gp100_sim: false,
        gp100_live: false,
        dry_run: false,
    };
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--sprint" => cli.command = clock(cli.command, Goal::Sprint, "--sprint")?,
            "--ndiv" => {
                let ndiv = parse_ndiv(value(rest.next(), "--ndiv")?)?;
                cli.command = clock(cli.command, Goal::Custom(ndiv), "--ndiv")?;
            }
            "--card" => cli.cards.push(value(rest.next(), "--card")?.parse()?),
            "--events" => cli.events = true,
            "--simulate" => {
                one_simulation(&cli, "--simulate-p100")?;
                cli.simulate = Some(simulated(value(rest.next(), "--simulate")?)?);
            }
            "--simulate-p100" => {
                one_simulation(&cli, "--simulate")?;
                cli.simulate = Some(simulated(value(rest.next(), "--simulate-p100")?)?);
                cli.gp100_sim = true;
            }
            // `--demo` is `--simulate 4`: the shape of the machine the hack
            // was qualified on.
            "--demo" => cli.simulate = Some(4),
            "--dry-run" => cli.dry_run = true,
            "--gp100-live" => cli.gp100_live = true,
            "-h" | "--help" => cli.command = Command::Help,
            other => return Err(format!("unknown option {other:?}")),
        }
    }
    if cli.events && cli.command == Command::Status {
        return Err("--events goes with apply or restore".into());
    }
    cli.cards.sort();
    cli.cards.dedup();
    Ok(cli)
}

/// `--simulate` and `--simulate-p100` set different cards: give one.
fn one_simulation(cli: &Cli, other: &str) -> Result<(), String> {
    if cli.simulate.is_some() {
        return Err(format!("give one simulation: --simulate or {other}"));
    }
    Ok(())
}

/// `apply` with a clock option: the option's goal, unless another clock
/// option already set one.
fn clock(command: Command, goal: Goal, option: &str) -> Result<Command, String> {
    match command {
        Command::Run(Goal::Daily) => Ok(Command::Run(goal)),
        Command::Run(Goal::Sprint | Goal::Custom(_)) => {
            Err("--sprint and --ndiv both set the clock: give one".into())
        }
        _ => Err(format!("{option} goes with apply")),
    }
}

/// An `--ndiv` value: from the lowest stock NDIV of any supported card up to
/// [`MAX_NDIV`]. Whether it is at or above a given card's stock, and at or
/// below its ceiling, is checked against that card.
pub fn parse_ndiv(text: &str) -> Result<u8, String> {
    let min = V100_MODELS
        .iter()
        .chain(GP100_MODELS)
        .map(|m| m.stock_ndiv)
        .min()
        .unwrap_or(MAX_NDIV);
    match text.parse() {
        Ok(n) if (min..=MAX_NDIV).contains(&n) => Ok(n),
        _ => {
            let mhz = |n: u8| REF_MHZ * f64::from(n) / f64::from(STOCK_MDIV * STOCK_PLDIV);
            Err(format!(
                "--ndiv takes {min} to {MAX_NDIV} ({:.1}–{:.1} MHz, 13.5 MHz steps), not {text:?}",
                mhz(min),
                mhz(MAX_NDIV)
            ))
        }
    }
}

fn value<'a>(arg: Option<&'a String>, option: &str) -> Result<&'a str, String> {
    arg.map(String::as_str)
        .ok_or_else(|| format!("{option} needs a value"))
}

fn simulated(count: &str) -> Result<usize, String> {
    match count.parse() {
        Ok(n) if (1..=MAX_SIMULATED).contains(&n) => Ok(n),
        _ => Err(format!(
            "--simulate takes 1 to {MAX_SIMULATED} cards, not {count:?}"
        )),
    }
}
