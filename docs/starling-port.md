# Porting Starling's engine into Volt Plus

Volt Plus is a fork of **Horizon Android** (which became **Starling**) taken on
2026-11-07. Everything shader-pack related in this tree is that fork point plus
whatever we have fixed by hand since; Starling's own copy has moved a long way. This
document is the map for closing that gap, with the measurements it is based on.

## Where the two trees stand

| | commit | date | what it is |
|---|---|---|---|
| merge base (this fork's parent) | `fa548eb7a` | 2026-11-07 | `android` branch of starling-client/starling |
| tip being ported | `65af189eb` | 2026-11-29 | `starling` branch, where development happens |
| our branch | `arena/99063b6b-volt-plus` | — | the fork plus the fixes below |

The two refs are fetched on demand by `tools/starling_sync.py` into `refs/starling/base`
and `refs/starling/tip`, so no remote has to be configured.

**Licence:** since `65af189eb` Starling ships PolyForm Shield plus Additional Terms.
Its *code* is still the MIT code from `97dd36553` — that commit touches only the
README, and the Shield branch (`sync-sunrise-1`, a full Sunrise rewrite) is not what
this port takes. Do not pull `sync-sunrise-1`; do not copy `LICENSE`/`README`.

**Not a merge.** A real `git merge` pulls 9,591 files along (Android host, assets,
docs, CI), and the fork point is not `merge-base`-clean. Port by intent, subsystem by
subsystem, with a compiler open.

## What this fork already has from Starling, by hand

* `7f6ef75af` / `d9faa221c` — the pack crash guards: GPU programs are not built on the
  game thread on GL/GLES, and a pack that faults the driver is blocked instead of
  retried (`shader-pack.blocked`, launcher recovery, `crash::contain` around both
  install paths, unblock on re-pick, `Game::shut_down` clears the pending list).
* Starling's pack safeguards: a pack that does not fit the device is held back instead
  of half-installed ("Turn Off Heavy Packs", GLES unfit hold-back).
* Starling's comment-and-code for `PackPost::resize`: free the old targets **before**
  making the new ones and wait for the GPU (`PollType::wait_indefinitely`), because a
  world-sized pair of targets allocated next to the menu-sized pair is what killed the
  process on the menu-to-world transition. Plus a launch-time log line naming the pack
  footprint against `device.limits()`.

That last one is the difference between "the menu works and the world kills the app"
and "the world comes up": the pack was never rejected, it was run at twice the video
memory it needed.

## The measured divergence (361 files, engine only)

```
third_party/naga/            crates/horizon-shaders/       crates/horizon-shader-api/
crates/horizon-client-render/src/gfx/pack_*                crates/horizon-client-render/src/pack_*
crates/horizon-client-render/src/shader*                   crates/horizon-client/src/game/shader_packs.rs
```

* 183 — Starling never touched them. Nothing to do.
* 132 — **we** never touched them, so Starling's version *is* the change (`take`).
* 16 — both sides landed on identical bytes.
* 30 — both changed (`merge`), 88 conflict blocks in a dry run.
* 0 / 4 — deleted on one side only.

Ranked by how much each side moved against the base (ours / theirs, in changed lines),
which is the honest measure of merge difficulty:

| file | ours | theirs | reading |
|---|---|---|---|
| `gfx/pack_hand.rs` | 1 | 206 | take theirs, re-add our line |
| `gfx/pack_textures.rs` | 1 | 78 | same |
| `gfx/pack_weather.rs` | 1 | 8 | same |
| `shader-api/reference.rs` | 1 | 204 | same |
| `horizon-shaders/lib.rs` | 1 | 21 | same |
| `gfx/pack_entities.rs` | 2 | 1468 | same |
| `gfx/pack_draw.rs` | 3 | 59 | same |
| `gfx/pack_atlas.rs` | 6 | 1049 | same |
| `gfx/pack_post.wgsl` | 6 | 44 | same |
| `gfx/pack_sky.rs` | 6 | 139 | same |
| `shader-api/lib.rs` | 8 | 2 | ours wins |
| `naga/front/glsl/types.rs` | 9 | 32 | theirs, small |
| `shader-api/block_ids.rs` | 11 | 3 | ours wins |
| `naga/front/glsl/parser/functions.rs` | 23 | 12 | ours wins |
| `shader-api/check.rs` | 23 | 139 | theirs, keep ours |
| `naga/front/glsl/functions.rs` | 68 | 95 | real merge |
| `horizon-shaders/preprocess.rs` | 104 | 104 | real merge |
| `naga/front/glsl/geometry.rs` | 120 | 122 | real merge |
| `shader-api/inputs.rs` | 142 | 164 | real merge |
| `horizon-shader-api/package.rs` | 1755 | 60 | **ours wins outright** (our own .hshader packager) |
| `gfx/pack_uniforms.rs` | 168 | 2360 | mostly theirs |
| `horizon-shaders/macros.rs` | 403 | 363 | real merge |
| `shader-api/manifest.rs` | 408 | 492 | real merge |
| `translate/scan.rs` | 421 | 511 | real merge |
| `shader-api/stages.rs` | 431 | 606 | real merge |
| `gfx/pack_post.rs` | 646 | 3473 | **the hub**: see below |
| `translate/rewrite.rs` | 991 | 1003 | real merge |
| `translate/mod.rs` | 2358 | 3092 | hardest |

`pack_post.rs` is the hub of the render side and Starling split it into a
`gfx/pack_post/` module directory (42 new files there). Nothing else in `gfx/pack_*`
compiles against our `pack_post.rs`: those modules talk to `PackPost`'s internals. So
the order below is not a preference, it is the dependency graph.

## Order of work

1. **`third_party/naga`** — 4 take-theirs, 3 small merges where ours wins. It is a
   vendored crate consumed through `horizon-shaders`; nothing above it changes shape.
2. **`crates/horizon-shaders`** — translate/preprocess/macros/condition. Every file
   here is called by `horizon-shader-api` and indirectly by the pack loader, so this is
   where "a pack Starling runs, we cannot parse" gets fixed.
3. **`crates/horizon-shader-api`** — manifest/stages/inputs/check, keeping our
   `package.rs`.
4. **`crates/horizon-client-render/src/gfx/pack_post*`** — the module split, then the
   `pack_*` consumers in the order of the table above (easiest first, so each commit
   is small enough to bisect).
5. **`crates/horizon-client/src/game/shader_packs.rs`** — the install path, last, when
   the types it hands to the renderer finally exist.

Each step is its own commit and its own debug build; a red build means the step is
incomplete, not that the next one should be tried.

## The tool

```
python3 tools/starling_sync.py --report                      # measurement, writes nothing
python3 tools/starling_sync.py --apply --only take           # the 100 mechanical files
python3 tools/starling_sync.py --apply --only take,merge --path crates/horizon-shaders
```

`--report` prints the buckets and names every file that would be merged; `--apply`
writes the chosen buckets and refuses the handful listed in `NEEDS_A_HUMAN` unless
`--force` is given, because those need a person with a compiler, not a script. Files
merged by the script keep their `<<<<<<<` markers; the script prints how many blocks
each one has.

## Verifying without a toolchain

This sandbox cannot build Rust (no toolchain, no `static.rust-lang.org`), so the loop is
GitHub Actions: `.github/workflows/volt-plus-debug.yml` builds a debug APK for both
ABIs, and its check-run **annotations** carry the compiler errors (the raw log endpoint
is not reachable from here, the annotations are):

```
gh workflow run volt-plus-debug.yml --ref <branch>
gh api repos/decreased890-del/volt-plus/commits/<sha>/check-runs \
  -q '.check_runs[] | select(.name|test("arm64")) | .output.annotations_url'
```
