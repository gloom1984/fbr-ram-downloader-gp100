**we recommend disabling ecc to avoid page retirement if you land on a bad clock**
# FBR RAM Downloader NVIDIA

> **Fork note:** this is a fork of [FBR-ROM/FBR-RAM-Downloader](https://github.com/FBR-ROM/FBR-RAM-Downloader)
> with **GP100 (Tesla P100) HBM2 support** added: per-chip register facts, unicast-only PLL
> writes, a `--gp100-live` gate, register-readback verification and field stability data from
> 2× Tesla P100-PCIE-16GB + 1× Tesla V100-SXM2. The GV100 (V100) path is unchanged, byte for
> byte. Details: [GP100 (Tesla P100) support](#gp100-tesla-p100-support) · upstream discussion:
> [FBR-ROM/FBR-RAM-Downloader#3](https://github.com/FBR-ROM/FBR-RAM-Downloader/issues/3).

Live HBM2 memory clock unlock for every NVIDIA Tesla V100 in a machine — no VBIOS flash, no driver reload, no reboot — wrapped in a 4-color cracktro, with a `--headless` mode for scripts and systemd.

Greetings: Amp Code, Defame, DNV, Eth Strat, Franck (TP art), Gary, Gina, Helix Collective, Jeeva, Jensen Huang, Manik, Nvidia, Nous Research, Onslaught, Rob, Stableshaman, Thinking Machines, Ziggy.

Read more here [FBR ROM](https://fbrrom.com/posts/fbr-ram-downloader)

![FBR RAM Downloader](preview.gif)

## Quick start

Try the simulated cracktro straight from a checkout (self-contained, no Rust/Nix/root required):

```sh
git clone https://github.com/FBR-ROM/FBR-RAM-Downloader
cd FBR-RAM-Downloader
./demo/run.sh
```

### Install (x86-64 Linux)

One command puts `fbr-ram-downloader` on your `PATH`, installs the static `v100-unlock` agent root-owned at `/usr/local/sbin/v100-unlock`, and writes a `/etc/sudoers.d/fbr-ram-downloader` rule for your user:

```sh
sudo ./install.sh
```

Options:

```sh
./install.sh --dry-run                 # preview without root
sudo ./install.sh --prefix /opt        # install to /opt instead of /usr/local
sudo ./install.sh --user arikami       # grant the sudoers rule to arikami
sudo ./install.sh --no-sudoers         # skip the sudoers rule
sudo ./install.sh --uninstall          # remove installed files and sudoers rule
```

`install.sh` is idempotent — re-run it after pulling updates.

### Nix

```sh
nix run .                  # run the cracktro directly
nix build .                # -> result/bin/fbr-ram-downloader
nix build .#agent          # -> result/bin/v100-unlock (Linux)
nix profile install .      # install into your nix profile
```

Or import the flake:

```nix
inputs.fbr.url = "github:FBR-ROM/FBR-RAM-Downloader";

environment.systemPackages = [
  inputs.fbr.packages.${system}.default   # cracktro
  inputs.fbr.packages.${system}.agent     # v100-unlock (Linux)
];
```

## Usage

```sh
fbr-ram-downloader --headless --dry-run   # safe first step: survey, write nothing
fbr-ram-downloader                        # real unlock, interactive cracktro
fbr-ram-downloader --sprint               # 1080 MHz (+23%) instead of 1053 MHz (+20%)
fbr-ram-downloader --ndiv 72              # any 13.5 MHz step: 27 × 72 / 2 = 972 MHz
fbr-ram-downloader --headless             # real unlock, plain text (scripts / systemd)
fbr-ram-downloader --host c4130           # run on remote V100 host c4130 over ssh
fbr-ram-downloader --demo                 # simulated download: no hardware, no root
```

Keys in interactive mode: `q` / `Esc` / `Ctrl-C` quit (cancels and rolls back any changed cards), `m` mute/unmute, mouse drag spins the 3D model.

| Flag | Effect |
|------|--------|
| `--demo` | Simulated download: no hardware, no root |
| `--headless` | Stream `v100-unlock` plain text to stdout, no TUI |
| `--host HOST` | Run on V100 host `HOST` over ssh |
| `--dry-run` | Survey every card and report what would change; write nothing |
| `--sprint` | Target 1080 MHz instead of daily 1053 MHz |
| `--ndiv N` | Target `27 MHz × N / 2`, N from the card's stock up to 82 (1107 MHz) |
| `--fast` | Skip status-line pacing in the cracktro |
| `--grey` | Grey Quarttrochrome palette (default: Green) |
| `--dark` / `--light` | Force terminal theme instead of OSC 11 auto-detect |
| `--music FILE` | Play a specific audio track (default: auto-detect `music/`) |
| `--no-music` | Start with music off |
| `--dump [N [W H]]` | Print N frames at W×H to stdout and exit |
| `--layout [W H]` | Print computed layout for W×H and exit |
| `-V`, `--version` | Print version and exit |
| `-h`, `--help` | Print usage and exit |

Exit codes (`--headless` and `v100-unlock`): `0` at target (or dry run), `2` refused / nothing changed (or bad flags), `3` rolled back to starting clocks, `4` unknown hardware state (power-cycle host).

### `v100-unlock` directly

```sh
v100-unlock status                # measure every card's live clock (read-only)
v100-unlock apply                 # raise to 1053 MHz (+20%)
v100-unlock apply --sprint        # raise to 1080 MHz (+23%)
v100-unlock apply --ndiv 72       # set 27 × 72 / 2 = 972 MHz (+11%)
v100-unlock apply --dry-run       # survey and report, write nothing
v100-unlock restore               # return to stock clocks
v100-unlock apply --demo          # 4-card simulated run (no hardware, no root)
```

Tesla P100 (GP100) cards are supported too: `apply` raises them to 837 MHz
(+17%), with a ceiling of 850.5 MHz. A GP100 is programmed site by site and
verified by its registers alone (no DRAM counters are known), and live GP100
writes are unverified on the stock driver — so they need `--gp100-live`.
Simulate with `--simulate-p100 N`. Stability is per-card — validate before daily
use (see [GP100 (Tesla P100) support](#gp100-tesla-p100-support)).

Additional flags: `--card BDF` (repeatable), `--simulate N`, `--simulate-p100 N`, `--events`, `--gp100-live`.

### Apply on boot (systemd)

```ini
# /etc/systemd/system/v100-unlock.service
[Unit]
Description=Raise Tesla V100 HBM2 memory clock to 1053 MHz
After=multi-user.target

[Service]
Type=oneshot
ExecStart=/usr/local/bin/fbr-ram-downloader --headless

[Install]
WantedBy=multi-user.target
```

```sh
sudo systemctl enable --now v100-unlock.service
```

## GP100 (Tesla P100) support

Tesla P100 (GP100) cards get the same live HBM2 memory-clock treatment as the
V100s — but GP100 differs from GV100 in every register fact, so it runs on its
own code path. P100s are plentiful ex-datacenter HBM2 hardware and the stock
715.5 MHz leaves headroom on the table; the silicon margin, however, is per-card,
so every GP100 write is gated, canaried and register-verified.

### Verified clocks (field data, one sample)

| NDIV | MHz | Δ vs stock | Status on our P100-PCIE sample |
|---|---|---|---|
| 53 | 715.5 | — | stock |
| 59 | 796.5 | +11% | **daily clock** — battery 14/14, 141,571-token prefill clean, zero ECC |
| 62 | 837 | +17% | **fails** — uncorrectable ECC on a 100,411-token prefill |
| 63 | 850.5 | +19% | untested (`--sprint` level) |
| ≥ 64 | ≥ 864 | — | refused by the tool (text-diff 3/21) |

Per-card margin varies (another public sample runs 837 MHz clean over 130+ runs),
so validate before daily use — the rule of thumb from our work: **+10% is
reliably stable, +15% is a lottery**.

### Using it

```sh
v100-unlock status                                        # live clocks of every card (read-only)
v100-unlock apply --simulate-p100 2 --ndiv 59             # rehearsal: 2 simulated P100s, no root
sudo v100-unlock apply --card 0000:01:00.0 --dry-run      # survey the real cards, write nothing
sudo v100-unlock apply --ndiv 59 --gp100-live             # 796.5 MHz — the verified daily clock
sudo v100-unlock apply --ndiv 59 --gp100-live --card 0000:01:00.0   # ...one card at a time
sudo v100-unlock status --card 0000:01:00.0               # afterwards: the registers are the truth
sudo v100-unlock restore --gp100-live                     # back to stock (a reboot does it too)
```

Avoid a bare `apply` on a P100: its default goal is 837 MHz, the clock our sample
fails. Name the NDIV explicitly (`--ndiv 59`) and keep `--gp100-live` — it is
required for every GP100 write, `restore` included.

### Register facts

| Fact | Value |
|---|---|
| PLL registers | `HBMPLL_CFG 0x901248`, `HBMPLL_COEFF 0x901250`, each + site × `0x4000` |
| Sites that answer | 2, 6, 10, 14 — programmed one by one (unicast) |
| Broadcast window | `0x9A1000..0x9A2000` — never read, never written (PRI-hang risk) |
| Memory clock | 27 × NDIV / 2 MHz (MDIV 1, PLDIV 1); stock NDIV 53 = 715.5 MHz |
| PLL lock bit | CFG bit 5, the same as GV100 |
| Verification | register readback + lock wait only — no GP100 DRAM counters are known |

COEFF values for the ladder: stock 53 = `0x00013501` (715.5 MHz), 59 =
`0x00013B01` (796.5), 62 = `0x00013E01` (837), 63 = `0x00013F01` (850.5).
Values ≥ 64 (864 MHz and up) failed text-diff tests (3/21) at a 1328 MHz core
and are refused by the tool.

### How a GP100 write happens

Four unicast site writes — never the GV100 multicast register, never the broadcast
window. Between site writes the code re-reads `PMC_BOOT_0` as a canary: if the bus
stopped answering, the loop halts instead of writing into a hung PRI. Every write
is followed by a readback of CFG/COEFF and a wait on the lock bit. Any GP100 write
requires `--gp100-live`: live NDIV writes are unvalidated on the stock driver and
can hang the card. `status`, `--dry-run` and `--simulate-p100 N` write nothing.

### Field stability data (one sample, ECC on)

2× Tesla P100-PCIE-16GB (device id 0x15f8, VBIOS 86.00.41.00.06, driver
580.196.07) under inference load with long prefills:

- **NDIV 62 (837 MHz, +17%)** — a 14/14 quality battery passed, but a 100,411-token
  prefill hit **uncorrectable ECC errors** (2 volatile errors on the GPU that had
  1 historical retired single-bit page). The engine died; the card needed a reboot.
- **NDIV 59 (796.5 MHz, +11%)** — battery 14/14 plus a 141,571-token prefill at
  2122.5 tok/s: zero ECC errors, zero Xids. This is the daily clock.

Per-card margin varies — other public P100 reports describe 837 MHz as clean over
130+ runs on a different sample. Rule of thumb from our work: **+10% is reliably
stable, +15% is a lottery**. With ECC enabled the error is at least caught instead
of silently corrupting data — but it still costs a crash. The tool warns whenever
a goal steps beyond validated values ("not validated: memtest it before relying on
it"); treat every non-ladder NDIV as unproven until you soak it yourself.

### Verifying the live clock

`nvidia-smi --query-gpu=clocks.current.memory` reports the driver's cached stock
number, not the live PLL — the registers are the only source of truth. A safe
read-only way to inspect them: open the card's `resource0` sysfs file, mmap one
4 KiB BAR0 page at a time `PROT_READ`, check `PMC_BOOT_0` identifies a GP100
(chip 0x130) before reading anything else, then read `HBMPLL_CFG`/`HBMPLL_COEFF`
per site with aligned 32-bit loads.

### Safety

- The change is live and volatile: a reboot puts stock clocks back.
- Order of operations: `--simulate-p100` → `--dry-run` → one card → the machine.
- After any change, watch ECC:
  `nvidia-smi --query-gpu=index,ecc.errors.uncorrected.volatile.total,ecc.errors.corrected.volatile.total --format=csv,noheader`
- After an uncorrectable ECC event, reset the card (reboot) before relying on it again.

## The numbers & how it works

| Mode | Memory clock | Bandwidth |
|---|---:|---:|
| stock | 877.5 MHz | 898 GB/s |
| daily (default) | 1053 MHz | +20% |
| `--sprint` | 1080 MHz | +23% |
| `--ndiv N` | 27 × N / 2 MHz | N = 66…82: 891–1107 MHz |

`--ndiv` picks any step the PLL can do at stock dividers, 13.5 MHz apart, from the card's stock clock (NDIV 65 on most V100s, 60 on the FHHL, 82 on the V100S) up to NDIV 82. Only NDIV 78 (the daily 1053 MHz) is validated, so any other value prints a warning: memtest it before relying on it. The same safety checks apply to every step: hardware-metered verification, and rollback if any card fails.

| `--ndiv` | Memory clock | vs 877.5 MHz | Bandwidth | Notes |
|---:|---:|---:|---:|---|
| 60 | 810 MHz | −7.7% | 829 GB/s | FHHL stock |
| 61 | 823.5 MHz | −6.2% | 843 GB/s | FHHL only |
| 62 | 837 MHz | −4.6% | 857 GB/s | FHHL only |
| 63 | 850.5 MHz | −3.1% | 870 GB/s | FHHL only |
| 64 | 864 MHz | −1.5% | 884 GB/s | FHHL only |
| 65 | 877.5 MHz | — | 898 GB/s | V100 stock |
| 66 | 891 MHz | +1.5% | 912 GB/s | |
| 67 | 904.5 MHz | +3.1% | 926 GB/s | |
| 68 | 918 MHz | +4.6% | 939 GB/s | |
| 69 | 931.5 MHz | +6.2% | 953 GB/s | |
| 70 | 945 MHz | +7.7% | 967 GB/s | |
| 71 | 958.5 MHz | +9.2% | 981 GB/s | |
| 72 | 972 MHz | +10.8% | 995 GB/s | |
| 73 | 985.5 MHz | +12.3% | 1009 GB/s | |
| 74 | 999 MHz | +13.8% | 1022 GB/s | |
| 75 | 1012.5 MHz | +15.4% | 1036 GB/s | |
| 76 | 1026 MHz | +16.9% | 1050 GB/s | |
| 77 | 1039.5 MHz | +18.5% | 1064 GB/s | |
| **78** | **1053 MHz** | **+20.0%** | **1078 GB/s** | **daily (default), validated** |
| 79 | 1066.5 MHz | +21.5% | 1091 GB/s | |
| 80 | 1080 MHz | +23.1% | 1105 GB/s | `--sprint` |
| 81 | 1093.5 MHz | +24.6% | 1119 GB/s | |
| 82 | 1107 MHz | +26.2% | 1133 GB/s | V100S stock; threw errors on the test SXM2 cards |

Bandwidth is the stock 898 GB/s scaled by clock. A value below a card's own stock is refused for that card, e.g. anything under 82 on a V100S.

NVIDIA locked V100 memory clocks in the driver at 877.5 MHz even though the same GV100 silicon runs at 1107 MHz in the V100S. With root access to PCI BAR0, a single write of the HBM PLL multiplier (`27 MHz × NDIV / 2`) to the write-only multicast register `0x98BC98` switches all 16 memory partitions live in ~0.1 ms — no VBIOS flash, no driver reload, no reboot.

Safety invariants:
- **Verified by hardware counters**: after all 16 partition PLLs lock, `v100-unlock` measures the real clock from each card's 36-bit DRAM cycle counters (no CUDA needed) and requires every PLL to land within 1 MHz of target.
- **All-or-nothing rollback**: if any card refuses, fails to lock, measures off-target, or you cancel (`q`, `Ctrl-C`, `SIGTERM`, `SIGHUP`, or closed stdin), every touched card is written back to its starting clock.
- **Volatile**: nothing is written to firmware; a reboot or `v100-unlock restore` returns stock clocks.

Validated on 4× V100-SXM2-16GB (`1053 MHz` daily memtest-clean, `+10.1%` plain decode and `+8–9%` speculative decode, byte-identical to stock; `1107 MHz` threw errors). All Tesla V100 PCI IDs are supported (the FHHL ships at 810 MHz, so daily is `+30%`; V100S at 1107 MHz is left untouched). Faster memory, not more: VRAM capacity does not change.

For how the cracktro and pluggable `Hack` trait are structured, see [ARCHITECTURE.md](ARCHITECTURE.md).

## Building & testing

With Nix:

```sh
nix develop
cargo test --workspace    # unit tests, 250+ size frame sweep, 3,000-run chaos soak, CLI & bundle tests
cargo build --release     # build the cracktro
```

Without Nix, install Rust (via [rustup](https://rustup.rs) or your distro) plus `pkg-config` and ALSA dev headers (`libasound2-dev` on Debian/Ubuntu, `alsa-lib-devel` on Fedora, `alsa-lib` on Arch, `alsa-lib-dev` on Alpine), then run `cargo test --workspace` and `cargo build --release`.

To rebuild the static musl agent and refresh `demo/`:

```sh
rustup target add x86_64-unknown-linux-musl
cargo build -p v100-unlock --release --target x86_64-unknown-linux-musl
cp target/release/fbr-ram-downloader demo/
cp target/x86_64-unknown-linux-musl/release/v100-unlock demo/
```

## Credits

- [amoghmunikote/cmpunlocker](https://github.com/amoghmunikote/cmpunlocker) (GPL-2.0): runtime unlock of CMP 170HX.
- [asm64-hooligan/cmpunlocker (`mem_overclock`)](https://github.com/asm64-hooligan/cmpunlocker/tree/mem_overclock) (GPL-2.0): single multicast write to `0x98BC98` and memory PLL map.
- [cachenetics/170tune](https://github.com/cachenetics/170tune) (MIT): userspace write sequence, all-ones false-lock check, write-back on timeout, exit codes. See [NOTICE](NOTICE).
- [duggasco/CMP100-210](https://github.com/duggasco/CMP100-210) (PolyForm Noncommercial / CC BY-NC): GV100 `PMC_BOOT_0` canary, write-only `0x98BC98`, per-partition PLL layout (no code included).
- `v100-overclock`: GV100 live `0x98BC98` verification, CUDA-free DRAM cycle counter meter, and 4× V100-SXM2-16GB qualification.

<3 FBR ROM
Sydney, Australia

## License

MIT — see [LICENSE](LICENSE). Derivative-work attributions: see [NOTICE](NOTICE).
