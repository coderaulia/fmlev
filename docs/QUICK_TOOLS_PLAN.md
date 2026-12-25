# Quick Tools and Preset Keys plan (from FM26 Studio screenshots, 2026-11-08)

Source: FM26 Studio's player "Quick Tools" sidebar and club "Preset Keys" sidebar (user screenshots), plus a static
read of its decompiled code. Their offsets are leads only. Each tool below needs the evidence ladder
(AGENTS.md Rule 3) before it counts as verified.

**Write policy (user decision, 2026-11-08):** every tool gets a write path, even unverified ones, because testing is
done on a throwaway save. Unverified tools are labelled "experimental" and need the experimental opt-in. Each write
still goes through `apply_transaction` (pre-read, write, readback, rollback). Rule 7 still applies: no vector
resizing or compaction, no allocated objects or strings, no code patches. A tool that can only be built that way is
listed as **blocked**, with the safe alternative.

Status: **done** = shipped and checked in game; **partial** = shipped but incomplete or not checked in game;
**todo** = not built; **blocked** = their method breaks Rule 7.

## Player Quick Tools

| Tool | Status | Our path / plan | Lead from FM26 Studio |
|---|---|---|---|
| Inspire (Max Morale) | done | `morale` preset, record+0x124 (= ACTUAL_PLAYER+0x26c) = 20, screen-verified | P+0x26c = 20 (same field) |
| Heal Player | experimental | `PUT /api/player/welfare {action: "heal"}` shortens the injury so FM26 ends it on the next day, and sets condition, sharpness and jadedness. The injury list is never resized. Not checked in game. | A+0xf8 list, A+0x258/+0x25a/+0x25c |
| Max Match Fitness | discovery | Verify condition, sharpness and jadedness before exposing writes | P+0x258/+0x25a/+0x25c |
| Destroy | partial | Morale part only: the player morale editor (set 1) and the squad tool `destroy` (morale 1). The condition drain waits for a verified condition offset. | UI "demoralize and drain condition" |
| Freeze Player | partial | Player morale can be frozen for one player at a time. The server checks every 1.5 s and stops on reattach or failed identity check. Stop freeze leaves the latest morale value in place. Live throwaway-save trial pending. | `PlayerFreezerService`, 1.5 s timer |
| Remove Unhappiness | experimental | `clear_unhappiness` ends the contract's open unhappiness events with today's date, as the game's own worker does. Not checked in game. | contract+0x30 ring |
| Remove Ban & Suspensions | todo | Scalar-only zeroing of ban record fields (+0x16 u16, +0x18/+0x1a/+0x1c/+0x1d). Their removal of the record from the list is **blocked**. | `ClearPlayerBansAndSuspensions` |
| Trained at Club (HGC) / Trained at Nation (HGN) | opt-in | Mastantuono’s club and nation records showed Fully Eligible after reload. A full list requires the approved remote allocation. Registration enforcement and later resizing remain unverified. | `EnsureHomeGrownStatus` |
| Register for UEFA | todo | Map per-player continental registration. We only have the manager bypass bit 0x100 today. | `RegisterPlayerForUefa` |
| Register (Domestic) | todo | Per-player domestic registration (lead: player +0x130 chain). Register Anytime opens the window only. | `RegisterPlayerForDomestic(Division)` |
| Move to another club | partial | `/api/transfer/move`, checked in game; no fee/history records (see Career history notes). Long term: use deal objects (`native_deals`). | they edit deal objects |
| Recall from Loan | unavailable live | `/api/player/loan/terminate` returns 501. The immediate recall button stays disabled. The Active loan editor can schedule an earlier return for supported loans. | `RecallPlayerFromLoan` |
| Reload Values | done | Load from game | - |
| Hidden attributes (Consistency, Dirtiness, Important Matches, Injury Proneness, Versatility) | check | Confirm they are in our 60-attribute editor and screen-verified | attribute tab |

## Club Preset Keys

| Key | Status | Our path / plan | Lead |
|---|---|---|---|
| Heal Squad | experimental | `POST /api/club/welfare {action: "heal"}`, one transaction per player. Not checked in game. | as Heal |
| Inspire Squad | partial | `POST /api/club/squad-tool {club_id, tool: "inspire"}` and the `morale_squad` preset; works for any club with a validated first-team member. Whole-squad run not checked live. | P+0x26c |
| Remove Unhappiness (squad) | experimental | `POST /api/club/welfare {action: "clear_unhappiness"}`. Not checked in game. | `RemoveSquadUnhappiness` |
| Destroy Rivals | partial | `POST /api/club/squad-tool {club_id, tool: "destroy"}`: morale 1 for every player of any club. Condition drain pending. Not checked live. | `BtnDestroySquad` |
| Max Fitness | todo | Squad version of Max Match Fitness | `MaxMatchFitness` |
| Tactical Familiarity | done | `POST /api/player/familiarity {squad}`, verified in game | - |
| Partnerships (100%) | todo | Map the per-player partnership list (lead P+0x328) and edit values in place; never resize | `MaximizeTacticalPartnerships` |
| Team Cohesion | todo | Lead P+0x17b = 100 plus jadedness 0. Map P+0x17b first. | `MaximizeSquadCohesion` |
| Clear Bans | todo | Squad version of Remove Ban (scalar-only) | `ClearSquadBansAndSuspensions` |
| Register Domestic / Register UEFA (squad) | todo | Squad versions of the player tools | `RegisterSquadForDomestic` |
| Unlock Registration | done | Register Anytime (manager dword +0x404 bits 0x100/0x200 plus stage gate), verified | same dword (+0x405) |
| UEFA Hook | blocked | Theirs is a code cave (RWX page plus a hook at RVA 0x1f9db60). We never patch game code. Alternative: per-player UEFA registration above. | `SquadEligibilityHookService` |
| Licensed Kits | todo (needs game) | The decompile is gone and the lead (club or team +0x18 -> obj +0x2e) is too vague to write blind. Map with FM26 running. | `WriteLicensedKit` |
| Unsackable | experimental | `GET/POST /api/manager/unsackable {enabled, experimental}`: bit 0x01 of the human manager dword +0x404 only (registration bits kept), readback and rollback. Lead only: not traced in the DLL, not checked in game. | `ManagerSecurityService`, +0x404 byte = 1 |
| Renew (+3 yrs) | partial | Per player `/api/player/contract/extend {years}`; squad `POST /api/club/squad-tool {club_id, tool: "renew", years}` (1..10, one transaction per player). Squad run not checked live. | - |
| Release / Expire | partial | Terminate contract (checked in game, per player); squad version is high risk | - |
| Apply to all squads | partial | Checkbox for Inspire, Destroy and Renew. Uses verified ownership of the club team vector and deduplicates squad entries. Read-only live checks completed. | checkbox |

## Other tools integrated on 2026-11-08

Transfer headline fees, loan repayments, sponsor annual values, board objective importance, club status and the
native prize table have live evidence recorded in [AGENTS.md](../AGENTS.md#api-welfare-staff-club-and-prize-retest-2026-11-08-fm26-pid-98701).
Financial statements and league standings are read-only. Embargo enforcement, competition payouts and the
effects of unverified metadata edits remain open.

## Suggested order
1. Cheap scalars on known objects: Unsackable, jadedness / Max Fitness, Destroy and Destroy Rivals, Licensed Kits,
   squad Renew.
2. Freeze Player (a job over existing verified writes).
3. Mapping work: bans, team cohesion, partnerships, unhappiness, per-player registration.
4. Blocked items: only if a Rule 7-safe path turns up.


## Read-only follow-up (2026-11-20)

On FM26 PID 41183, `fmscan entity`, `vec`, `graph` and the Rust squad resolver agreed on the club-owned team list.
Barcelona (index 1074, UID 1708) had two teams. Rust accepted 27 of 31 slots in the first team and 51 of 51 in the other team.
Persib Bandung (index 2078, UID 116140) had four owned teams, with four valid slots in the first and empty squad vectors in the other three.
The opt-in checks the player's full contract and skips players whose club ownership cannot be verified. In this save index 2313 belonged to HNŠK Moslavina Kutina.

For Lamine Yamal (index 40629, UID 2000256231), `fmscan dump 41183 0x13a04f6d0 48` returned raw
u16 values 10000, 80 and 8789 at the candidate ACTUAL_PLAYER offsets +0x258, +0x25a and +0x25c.
`fmscan player-data 41183 40629 2000256231 --record 0x13a04f5c8 --json` decoded
Consistency 16, Dirtiness 8, Important Matches 18, Injury Proneness 6 and Versatility 12.
Fitness field meanings and the hidden attributes still need in-game comparison.
No game-memory writes, day tick, or save/reload were performed.

## Club debt and embargo follow-up

The Bank loans card can zero the four monetary fields on all reviewed loans in one transaction.
The request names the selected club and carries the reviewed loan addresses. The server validates the
build, club identity, and loan list before writing. Loan dates, flags, records and vector bounds stay intact.
Embargo edits resolve the requested club while holding the session lock for the transaction. Both paths
require experimental opt-in. Their in-game enforcement and downstream financial effects still need a
throwaway-save trial.
