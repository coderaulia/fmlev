# Live read/write verification — 24 October 2026

## UI integration update — 2026-10-27

The FM26-style editor is implemented in `crates/fmlev-server/src/ui/` and assembled from
its manifest. See [UI architecture](docs/UI_ARCHITECTURE.md) for current controls and
[README screenshots](README.md#-overview--live-dashboard) for labeled demo views.
Every write draft requires the shared Save. Population is read-only in the current Nation UI;
transfer buttons and unsupported cheat cards are disabled pending the evidence ladder.
Staff writes remain experimental and require opt-in. The older evidence sections below are
historical observations, not additional proof from this UI refresh. No new live writes,
day ticks or save/reload validation were performed for this change.


FM26's IL2CPP `PersonReference`, `ClubReference`, `NationReference`, and
`CompReference` are handles, not simulation records. The previous domain writers
used test-layout offsets against those handles. They must not be used for live edits.

## Support status

| Feature | Live reads | Live writes |
| --- | --- | --- |
| Player names, IDs, profile data | Screen-independent native database reads (`discover_by_index`) & length-prefixed UTF-8 names | Not supported (names are pooled references) |
| Player attributes | Screen-independent direct layout verification (`verify_native_attributes`) | 60 technical/mental/physical/GK/hidden/personality fields with readback/rollback |
| Position aptitudes and feet | Native database record; validated native aptitudes & scaled feet | Native record write, identity validation, readback and rollback |
| CA/PA | Screen-independent validated native u16 fields; 1..200 | Native writes with readback/rollback |
| Contract wages and expiry | Ownership-checked full contract; weekly wage in GBP, auto team/club resolution | Weekly wage and expiry year, preserving month/day/flags |
| Contract termination | Native full contract, team squad vectors | Multi-object detachment releasing player as free agent with rollback |
| Free agent signing | Formatted 200-byte contract block, team pointers | Instantiates valid contract block with RTTI, sets team pointers, appends to squad |
| Loan recall | Native loan node and squad vector | Recalls player from loan, restores parent team pointers, clears loan node |
| Player move between clubs | Source and target team squad vectors, contract team pointers | Moves contracted player between squads (requires destination spare capacity) |
| Pending transfer acceleration | Agreement node future contract and priority event queue | Modifies scheduled join date in future contract (+0x44) and queue, or completes immediately |
| Squad numbers | Contract team and player squad number (+0x5d) | Sets squad number (1-99) and atomically swaps with teammate wearing it |
| Tactical familiarity | 8 native vectors at player -0x48 | Sets all vectors to 10000 (game's MAXIMISE action) |
| Condition, sharpness and injuries | ACTUAL_PLAYER +0x25c / +0x258 / +0x25a, injury list +0xf8 | Experimental heal: 10,000 condition and sharpness, injury length shortened to end on the next day. Not checked in game |
| Unhappiness | Contract +0x30 event ring | Experimental: open events end today. Not checked in game |
| Club balance & transfer budget | Native finance object at club +0x150 (user & opposition clubs) | Direct transactional write to balance (+0x14) and transfer budget (+0x7cc) |
| Club facilities | Club details +0x100 and finance +0x8b5 (user & opposition clubs) | Training, youth, coaching, recruitment, data analysis (+0x11e), and corporate facilities (1-20) |
| Club benefactor (Sugar Daddy) | Club finance +0x3c | Benefactor status (0=None, 1=Foreground, 2=Background, 3=Underwriter) |
| Club reputations & stadium | First team +0xa8, club +0x166, stadium +0x7c/+0x8c | First-team/world reputations (1-10000) and stadium capacity/expansion |
| Nation youth rating, macro & population | Containers at nation +0x108/+0x110, nation +0x1f0/+0x1ec/+0x1e4 | Youth rating (1-200), reputation (1-10000), economic factor, development code, population |
| Competition reputation & prizes | Native comp +0x188, raw GBP prize table | Reputation (1-200 native scale), league finishing position prize table |
| Competition stage squad rules | Stage rule entry at stage +0x1e0 vec | Live registration squad cap (+0x98 and +0xd6) |
| Register & squad numbers anytime | Human manager +0x404, comp stage rule entry +0x9a | Toggles manager registration bit 0x100, manager squad-number bit 0x200, and domestic stage gate byte 0x9a=1 |
| Raw memory tools | Explicit address and type | Explicit address/type, range and transfer validation |
| Offline demonstration data | Fixtures | Fixtures only; does not modify FM26 |

Unsupported saves return errors and do not mark a cached edit as persisted.
Entity fields without bindings must not be interpreted as verified game values.
Native direct and context save/poll/readback round-trips passed against Kurzawa in
PID 53451; original ratings were restored immediately. No save-file reload or
simulation-advance durability test has been performed.

## Saving

Autosave is disabled. Field changes remain pending until the relevant Save button
is clicked. Presets are staged for an explicit Save as well. Previously stored
autosave preferences cannot enable background writes.

## Native positions and footedness

Observed live records for Zulkifli Lukmansyah (index 65304, unique ID 2000448177)
and Layvin Kurzawa (index 38141, unique ID 85010869) establish:

- Position bytes at player + `0x08`, ordered by masks
  `1,2,8,16,4,128,512,1024,256,4096,8192,2048,16384,64,32`.
- Left/right foot at `0x2f`/`0x30`, scaled by five.
- Native person subobject at `0x140`, index at `0x148`, duplicate unique IDs at
  `0x14c` and `0x150`.

Discovery scans for index and duplicate IDs, requires native vtable pointers in
read-only memory pointing into executable memory, and correlates both feet and
at least 14 of 15 position values. At most one stale UI row is permitted because
Kurzawa's previous UI-only edit left WBL 20 while the native rating was 18.
Ambiguous or unmatched candidates are rejected. No process-specific player address
is compiled into the writer. Cached records validate process, index, IDs and both
vtables before every operation. SW is preserved because it has no editor field.

A manual edit patches only fields changed from its UI baseline onto freshly read
native positions. Thus an untouched stale UI WBL rating does not overwrite native
WBL. Non-position player changes are rejected before any write.

## Prior singleton corruption

The old numeric writer mutated shared `TypedValue.s_commonInts` payloads. This
session contained corrupt constants 9→11, 10→16 and 19→18. With explicit user
approval, exactly those three payloads were restored and verified. The original
bytes and object identities are recorded in `/tmp/fmlev-commonints-backup.json`.

The new cache writer only replaces validated binding references; it never edits
shared numeric payloads. Numeric reads can recover the canonical integer from
its pool index. Changing bindings does not itself persist simulation data.

## Verification result

- Workspace/all-targets: 123 Rust tests passed (122 passed, 1 ignored, 0 failed).
- Embedded UI: 37 Node DOM / JavaScript tests passed.
- C++ scanner synthetic suite: 57 tests passed with warnings-as-errors build.
- Native direct and context save/poll/readback/restore passed against the live game.
- `git diff --check` passed.

The running server was not restarted or deployed. Existing uncommitted work was
preserved; no commit or push was performed.

## Verification commands

```bash
rtk cargo test --workspace --all-targets
rtk proxy node --test crates/fmlev-server/tests/ui-save.test.cjs
# Read-only native discovery (open the corresponding profile in FM26 first):
rtk cargo run --release -p fmlev-core --example verify_native_positions -- 38141
```

The diagnostic optionally accepts `--round-trip` or `--context-round-trip` to
explicitly test an edit and restore all original positions and feet immediately.
Those flags write live memory. Its default mode is read-only.

The existing `verify_live_context` example is now read-only as well.

## Follow-up: Zulkifli live mismatch

A fresh check against FM26 PID 53451 found the editor process PID 217907 was
still running the deleted 15:27 executable, while the release binary on disk was
built at 15:51. Its `/api/context` returned Zulkifli (index 65304) with DL 20,
AMR 20, WBR 14 and left foot 14. Independent native discovery and current game
bindings agreed on DL 1, AMR 13, WBR 13 and left foot 8 (DR/right foot 20).

The current `--context-round-trip` diagnostic passed against Zulkifli: context
save, native readback, context poll and restoration of all original positions
and feet. Workspace tests (88) and UI tests (13) passed again. This establishes
the stale running editor mismatch and current native write behavior; visual
in-game confirmation and save/reload durability remain unverified. The user subsequently authorized replacing the running editor.

## Authorized restart and launcher controls

The old server was stopped and the current release started on port 41789.
The running HTTP `/api/context` now agrees with the native Zulkifli record:
DL 1, AMR 13, WBR 13, left foot 8 and DR/right foot 20. An HTTP player Save
changed DR 20 to 19, a fresh context poll confirmed 19, and an HTTP Save restored
all original positions and feet. Visual in-game confirmation and save/reload
durability are still unverified.

`start.sh` now supports start/restart/stop/status and optional `--background`
through `tools/server_control.py`. It inspects the listener's executable, detects
old binaries, serializes lifecycle commands, builds before stopping the old
server, and refuses to stop unrelated port owners. Foreground launchers remain
attached, including when reusing an existing server. Seven lifecycle regression
tests pass. Live checks passed for duplicate prevention, Ctrl+C on a new server,
Ctrl+C on an existing server, and background restart. The server was left running
in background mode with output in `~/.local/state/fmlev/server.log`.

## Native attribute editing and loaded-player discovery

The former positions-only guard rejected legitimate attribute edits, including
Dion Markx's Passing. A native writer now supports 34 technical, mental and
physical fields in the player block at `+0x17..+0x4c`. Ratings use a native
0..100 scale and displayed `max(1, (raw + 2) / 5)`. Initial calibration checks
all 34 values against observed game bindings, as well as the separately verified
identity/positions/feet layout. This first implementation was subsequently extended as described below.

Player Save requests can include `changed_fields` (for example
`["attributes.passing"]`). The server merges only these fields into its latest
snapshot, so stale CA, names or contracts cannot hitchhike on an attribute edit.
The UI also stops silently replacing CA with an attribute-based recommendation.
Unsupported explicit edits report their exact field paths before any writes.
Mixed position/attribute saves validate every edit up front, verify native
readback, and roll back exact original bytes on failure, preserving fractional
native ratings. Live polling reads native attributes rather than stale bindings.

With one calibrated player, **Scan Loaded Players** (`POST /api/players/discover`)
scans the validated native player vtable, then checks each record's person
vtable, index, duplicate UID, position/foot ranges, attribute ranges and bounded
native first/surname strings. Ambiguous indices are excluded. The live scan in
PID 53451 indexed **49,467** loaded players, including Lionel Messi. This is a
scan of loaded records, not proof that every player in every database is loaded.
The type and addresses are learned from the running process; no player-specific
address or index is compiled into the discovery or write paths. Search dropdown
responses are capped at 100 matches and expose the total match count.

Dion (index 54762, UID 2000249370): HTTP Save Passing 14 -> 15 changed native
player+0x1e from 70 -> 75. Only that byte changed across a 512-byte snapshot;
three context polls retained 15. Deliberately stale CA and wage values in the
request were ignored because they were not explicit edits. Original bytes were
restored and Passing returned to 14. Selection/write/readback also passed using
the indexed player cache. Game UI visual confirmation and save/reload durability
remain unverified. No commit or push was performed for this follow-up.

## Extended player fields

Reference evidence: [FMSuperScout native field map](https://github.com/mavarobli/FMSuperScout/blob/6af51d4959790ade94e4a575f5555338dc90a851/plugin/Fields.cs).
The reference player base is 0x148 before this project's validated player
subobject: positions and attribute block locations line up exactly. The source
also resolves the previously ambiguous Composure (`+0x4b`) versus Concentration
(`+0x4c`) ordering. No third-party implementation code was copied.

The attribute schema now exposes 60 fields, including Marking, Long Throws,
Punching, Dirtiness and Controversy, which previously had no model/UI fields.
Performance and hidden playing attributes use the native 0..100 scale;
personality bytes are unscaled 0..20. CA/PA are checked u16 values at
`+0x11c/+0x11e`. Native data supersedes cached bindings on selection and polling.

Full contracts are followed through player+0x1e8. Every access checks the
contract vtable, writable object region, and backlink to this player's person
subobject. Weekly wage is a u32 GBP value at contract+0x20; expiry is a packed
calendar date at +0x48. Year edits retain the month/day and packed flags, with
February 29 clamped to February 28 in non-leap years. Missing/unowned/invalid
contracts fail before writes. Mixed attribute/CA/PA/contract saves use a single
checked transaction and exact-byte rollback. Names, nationality/transfers,
fitness/morale, release clauses and squad-status/happiness changes, and other
entity writers remain outside the verified write schema; an explicit edit to
one reports its precise field path instead of pretending success.

### Extended live proof

In PID 53451, after indexing 49,467 loaded players, a mixed HTTP Save on Dion
changed Passing 14->15, Handling 3->4, Professionalism 12->13, CA/PA 80/104->81/105,
weekly wage GBP 542->543, and expiry 2028-05-31->2029-05-31. Independent native
player and contract snapshots showed only the requested field bytes changed;
three context polls retained every edit. All original player and contract bytes
were restored exactly, and the previous selection/follow mode was restored.
The recovery snapshot is local at `/tmp/fmlev-dion-extended-backup.json`.

Automated proof: 101 Rust tests, 16 UI behavior tests, and 7 launcher tests.
Coverage includes mixed attribute/ability/contract writes, contract ownership
rejection before any write, exact fractional-byte rollback, calendar/flag
preservation, explicit changed-field merging, all 60 UI attribute controls,
identity and range checks, and native-type peer discovery. The editor is running
the updated release. This follow-up remains uncommitted and unpushed.


## Update — 25 October 2026 (native club and competition fields)

| Feature | Live reads | Live writes |
| --- | --- | --- |
| Club balance and transfer budget | Native finance object | Native write with readback/rollback; verified in game (balance month-end persistence unconfirmed) |
| Club income, expenditure, facilities | Bindings | Not supported: UI caches are overwritten by the game; native sources not located |
| Competition prize money | Native i32 table (identified by Rules-page values) | Native write with readback/rollback; verified on the Rules page, season-end payout unconfirmed |
| Competition rules (subs, foreign, squad) | Not located | Not supported |
| Tactical familiarity | Per-player object at record - 0x48 | Native write to the maximum (same as the game's action); verified for a player and a whole squad |
| Register anytime | Manager flag + per-competition stage rule byte | Native write, reversible; verified for La Liga and the Champions League |
| Squad number | Native contract + 0x5d | Native write with teammate swap, readback/rollback; verified in game (visible after next day) |

Never write player + 0x248. Older notes call it the injury vector; it is the previous-club pointer. Clearing it crashed FM26 at `game_plugin.dll+0x33af065` and the damage was saved into the career.

## Contracts and transfers (Phase 4)

- **Extend contract (verified in memory):** `POST /api/player/contract/extend {player_id, years?}` writes the expiry word at contract + 0x48 (year in the high 16 bits, flags `0xfe00`, 1-based day of year), with readback and rollback.
- **Terminate (not implemented):** setting expiry to the in-game date did not release the player after the date passed. The route returns 501.
- **Sign / loan (not implemented):** a signing allocates a new contract (record + 0x1e8) and an agreement object (record + 0x1e0); a loan adds an agreement object (record + 0x1f0) holding the person, the loan team and start/end dates. Memory writes cannot create these. A contract's team pointer (+0x10) is a team object (first team, B team, U19s), not the club. Both routes return 501.
- **Diagnostics:** `tools/fmscan` and the `inspect_contract`, `find_refs`, `snapshot_player` examples.

## Native editor saves (Phase 11)

- Editors load verified native values (`/api/{club,nation,competition}/native`) and Save writes only fields changed from the loaded copy; untouched controls never overwrite native data.
- Verified in game: club facilities, competition reputation (label changes after reopening the page), Register Anytime. Nation youth rating writes persist but have no on-screen label.
- Transfer actions (terminate, loan recall, move, signing, accelerate) are implemented but **not verified in game**; treat them as experimental and test on a throwaway save only.

## Update — 26 October 2026 (settings, role presets, nationality discovery)
- **Display settings**: UI-only (currency, measurement, wage period). Native values stay raw GBP / metric; no game-memory writes, so no in-game proof is needed.
- **Role presets**: compose the existing verified attribute, position and CA/PA writes through the normal player Save. Not verified in game: role attribute lists are the standard FM model, not FM26's role screens; CA increase is a heuristic (1.5 per attribute point).
- **Nationality rules (read-only discovery, unverified)**: nation record `+0x1ed` years to gain nationality (tag `Nygn`), `+0x1eb` gain type (tag `Ngct`, values 1/2, labels unknown), bit `0x02` of `+0x1e9` no-dual-nationality (tag `Nndn`). Not compared with the Nation screen yet; no Rust/UI support. Details in `AGENTS.md`.

## Update — 27 October 2026 (registration doctor, preferred moves and staff discovery)
- **Registration doctor (read-only)**: reads the La Liga (51/67) stage gate +0x9a, manager bits 0x100/0x200, squad cap +0x98, home-grown quota +0x99 and squad-number cap +0x9b live on PID 5907 with no writes. All other gates are `unknown`.
- **Preferred moves (discovery, unverified)**: 64-bit bitset at `ACTUAL_PLAYER address + 0x348` matches the PPMs on screen for Mbappé, Yamal and Haaland; only bit 39 (Cuts Inside From Both Wings) is named so far. No Rust/UI support.
- **Staff (discovery, unverified)**: staff records identified (vtable at +0x100, identity at +0x108, names at +0x150/+0x158, stride 0x240). Attribute bytes are not mapped because the screen shows labels, not numbers. No Rust/UI support. Details in `AGENTS.md`.
- **Staff attributes (read-only, verified)**: `native_staff.rs` reads 22 staff attributes from the ACTUAL_NON_PLAYER record (offsets in `AGENTS.md`). Screen values from the open-profile bindings equal the reader for Guardiola, Maldini, Supriyatna, two scouts, a physio and a performance analyst; Rust and `fmscan` agree for all seven. No writes.

## Update — 28 October 2026 (live runbook, PID 5668, throwaway saves)
- **Search index**: counts, build time (1.85 s on 49,070 players) and query p95 (8.6 ms) recorded; six sampled entities equal `fmscan`; a second save rebuilt the index in under 10 s (user-confirmed). Players link to a club by the contract chain; staff now do too.
- **Preferred moves**: Mbappé bits {35, 39, 51}; only bit 39 (Cuts Inside From Both Wings) named and confirmed against the profile. Read-only.
- **Nation rules**: not verifiable on screen: FM26's Nation screen shows no nationality rules. Values stay unverified and withheld in the UI.
- **Staff information and contract (read-only, verified for three profiles)**: year of birth `R+0x18a`; contract link `R+0x1a8` to a `FULL_CONTRACT` (owner back-pointer `+0x8 == R+0x100`), weekly wage u32 `+0x20`, expiry `(year << 16) | day-of-year` at `+0x48`. Engonga (no contract, "N/A"), Pintus (£245K p/a to 30/6/2026) and Ortega (£345K p/a to 30/6/2027) match the screens. Reputation, CA/PA, job and role remain unavailable (screen shows labels or nothing). No staff contract writes.
- **Staff Open in game**: the staff profile on screen is detected from staff-only UI bindings (`POST /api/staff/open`); identity is validated natively. Staff search also matches the club name and shows the club.
- **Registration doctor (La Liga 51/67)**: gate closed = "Registration Restricted" and squad cap 25 match the screen; the home-grown rule (8) is not shown by the game and stays unconfirmed; the game allows a limited number of registrations while restricted (the limit is not mapped). Non-EU max 3, outfield max 23, squad salary cap and minimum squad 15 are not read.
- **Role presets**: Deep-Lying Playmaker Level 3 on Patrick Berg (outside the user's club, scout ranges only) persisted through a day tick and a save/reload. Role lists vs FM26's role screens, Levels 1-2, exact values and the CA rule are still unproven.
- **Owner-reported**: staff attribute edits, the competition prize table and role presets worked in game (no measurements recorded); no further role-preset testing is needed.
- **Audit follow-ups**: raw memory writes are bounds-checked and transactional, raw finance writes return 501, `POST /api/attach` is strict, core errors map to 400/404/409, Register Anytime restores the original manager bits, and the contract slot and transfer queue are found from process maps. Read-only live check: all 51,759 `FULL_CONTRACT` objects sit in one mapping at stride 0xc8 and the slot finder chose a zero block after the last one (matches an independent survey). The transfer-queue lookup is only synthetically tested.
- **Lock fix**: native records are located once and cached after an identity check; routes warm the cache outside the global lock. A cold club read took 1.24 s, a cached one 0.0 s, and 2,774 status calls during a cold read had a 47 ms maximum latency.

## Update — 31 October 2026 (cheats, stadium name)
- **Cheats**: Clear Negative Balance, Big Money, Prize Table x10 and Wonderkid Forge stage values in the normal editors; Save uses the earlier verified native writes. Not clicked in game; 1,000,000,000 balance was not tried in game.
- **Stadium name (read-only)**: `stadium + 0x40` (length-prefixed or two pooled references) read in Rust equals `fmscan` for six live clubs on PID 4496 (e.g. Camp Nou 62500/105000, Santiago Bernabeu 83186/95000, Coliseum 16500/18500); a club without a stadium record reports none and the UI shows Unavailable.

## Update — 1 November 2026 (transfer UI, club reputation)
- **Transfers**: terminate contract, move and sign free agent are available in the Contract tab behind an experimental checkbox and `experimental: true`; loan recall stays disabled. Earlier evidence: screen check and day tick on a throwaway save; save/reload not confirmed. No transfer was run in this session. `POST /api/club/squad-space` (read-only) shows the target club's spare first-team slots.
- **Club reputation**: editable native main-team reputation (1-10,000) in the Club header. Not checked against the game screen or after a day tick.
- **Contract squad status and release clause**: squad status is the byte at contract `+0x54` (1 Star, 2 Important, 3 Regular Starter, 4 Squad Player, 7 Fringe Player confirmed on the squad and contract screens); the release clause is the type-0 entry of the clause list at `+0x68`. Read values equal the game for Mbappe (Star Player, 864M), Fran Garcia (Squad Player) and Bruno Iglesias (Fringe Player, 43M). Writes are available through the player Save but were not tried in game. Happiness could not be located (derived by the game).
- **Off-scale feet**: players whose foot byte is not a multiple of 5 (generated youth, for example Reno Salampessy 74) were rejected by every player validator. The check is now only the 1..=100 range; the search index went from 49,035 to 52,752 players on the live save and Reno loads with native attributes and is editable.
- **Transfers (user-confirmed, 2 November 2026)**: terminate, sign and move with the required club, yearly wage and expiry worked in the game; the experimental opt-in was removed. Loan recall and accelerate remain untested. Fee path not separately reported.
