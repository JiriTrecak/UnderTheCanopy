# Operation reference

Authority: `crates/content/src/abilities/operations.rs` (fields), `abilities/rules.rs` (cross-field rules), `crates/content/src/items.rs` (fixed modifiers); runtime in `crates/sim/src/abilities/`.

Every entry in `onRelease`, a trigger's `operations`, a branch arm or `statuses` is one of these `op` values. Recipient fields (`target`, `query`, `filter`) are described in `definition.md`; how recipients are chosen at runtime is in `runtime.md`. The event column names the presentation event emitted per successful recipient (none for aura refreshes).

| op | Purpose | Event |
|---|---|---|
| `heal` | Restore health | `healed` |
| `damage` | Deal typed damage | `damaged` |
| `drain` | Remove health or mana, optionally give it to the caster | `drained` |
| `mana` | Grant mana | `manaRestored` |
| `status` | Apply a timed/linked status | `statusApplied` |
| `dispel` | Remove dispellable statuses, hurt hostile summons | `dispelled` |
| `summon` | Create units | `summoned` |
| `resurrect` | Raise corpses | `resurrected` |
| `revive` | Return the fallen holder hero (death trigger) | `revivalStarted`, then `revived`/`revivalCancelled` |
| `split` | Replace the caster with linked member units | `splitStarted`, `splitEnded` |
| `teleport` | Move units with clearance | `teleported` |
| `pull` | Drag units a step toward an anchor (vortexes) | none |
| `vision` | Temporary fog-of-war sensor | `visionCreated` |
| `convert` | Permanent ownership transfer | `converted` |
| `contain` | Swallow units into the source | `contained`, `digested`, `releasedContained` |
| `releaseContained` | Unload a carrier | `releasedContained` |
| `sacrifice` | Kill an owned unit as a cost | `sacrificed` |
| `illusion` | Images of units (D212) | none |
| `replaceItem` | The item whose use this is becomes another (D212) | none |
| `itemCharges` | Adds charges to the item this ability belongs to (D213) | none |
| `courier` | Sends the caster on a courier's round (D214) | none |
| `removeStatus` | Ends statuses of this ability on the recipients (D215) | none |
| `cooldown` | Takes ticks off the recipients' cooldowns (D215) | none |

## Resource operations: heal, damage, drain, mana

Shared fields: `target`, `query?`, `filter?`, `amount`, `scale?`, `record?`.

- `heal`: clamps at max health; never affects dead units.
- `damage`: requires `damageType`, a key of `damageTypes` in `rules/combat.json` (currently `melee`, `piercing`, `hero`, `siege` apply armour, `spell` ignores it). Mitigation order: damage immunity and the strongest `damageTakenPermille` increase/decrease → armor-class matchup and armor (types with `appliesArmor`) → `invulnerable` and item shields → mana shields → finite spell shields → health. Lethal hits use ordinary death, loot, experience and kill credit.
- `drain`: `resource: health|mana`, `restoreCaster`, `damageType`, `damagePerDrainedPermille` 0–2000 (default 0). Health drain is ordinary damage of `damageType` and transfers the damage actually dealt. Mana drain removes up to the recipient's mana; with `damagePerDrainedPermille` it also deals `floor(drained × permille / 1000)` damage (mana burn). `restoreCaster` gives the actual amount to a living caster that still has the original owner (clamped). In a swarm, restoration is carried home instead.
- `mana`: grants mana up to the recipient's capacity minus any reserved cast cost. Units without mana pools gain nothing.
- Chain retention multiplies these four amounts per hop (not status durations).

### scale and record

`scale` adds `floor(stat × permille / 1000)` to `amount` (result clamped 0–1,000,000):

```jsonc
{"source": "caster" | "target" | "recipient", "stat": "health" | "maxHealth" | "missingHealth" | "mana" | "maxMana" | "missingMana" | "attackDamage", "permille": amount}
{"source": "caster" | "target" | "recipient", "stat": "damageTaken", "ticks": amount, "permille": amount}
{"source": "result", "id": "recordName", "stat": "applied" | "count" | "health" | "maxHealth" | "mana" | "maxMana" | "kills", "permille": amount}
{"source": "distance", "permille": amount}
{"source": "stacks", "status": "statusId", "permille": amount}
{"source": "mapStat", "of": "caster" | "target" | "recipient", "stat": "agi", "permille": amount}
```

- `caster` and `target` (the primary unit aim) are snapshots for one release/impact/wave/pulse. `recipient` is read fresh for each recipient. Point aims have no `target` stats.
- D215: `attackDamage` is the unit's weapon damage now. `damageTaken` is the health it lost in the last `ticks` (1–400) ticks (a rewind heals it back, a curse echoes it). `distance` is world units from where the spell set out (the caster as it released; a delivery's launch point) to the recipient, so `permille: 10000` is 10 a world unit. `stacks` reads the recipient's stacks of a status of this ability (every source's together). `mapStat` reads one of the map's own stats (D206, `Unit.SetStat`: Defense of the Forest's `str`, `agi`, `int`). `permille` goes to 1,000,000 for every source.
- A `status` may carry a `scale` too: it lengthens the duration (`amount`, and `heroDuration` by as much). A stun that grows with the arrow's flight: `"amount": 4, "scale": {"source": "distance", "permille": 2500}`.
- `record: "name"` (heal, damage, drain, mana, sacrifice) aggregates successful recipients only: summed actual `applied` amount, `count`, their pre-operation `health`/`maxHealth`/`mana`/`maxMana`, and `kills` (recipients a damage or drain left dead, D215). A later branch can test a record with a `result` condition (`definition.md`). Records exist only within one program run; they never carry between waves, chain hops, pulses or casts. A record from an unchosen branch reads 0.

## status

| Field | Meaning |
|---|---|
| `id` | Status ID, unique in the ability. Reapplying the same ability+ID refreshes it (replaces; restarts duration and periodic clock). |
| `amount` | Duration in ticks (≥1); `0` with `lifetime: untilDeath`. Aura statuses use 1 (they refresh every tick). |
| `heroDuration` | Replaces `amount` on heroes. |
| `polarity` | `positive` or `negative`; used by dispels and AI scoring. |
| `dispel` | `true` if dispels can remove it. |
| `lifetime` | `duration` (default); `instance` (persistent abilities only: removed when the persistent instance ends; `amount` must outlast the pulse interval, e.g. 2× interval); `untilDeath`. |
| `modifiers` | Fixed stat modifiers (below). Default `{}`. |
| `rankedModifiers` | Amount-valued modifiers for `maxHp`, `healthRegenPerSecond`, `manaRegenPerSecond`, `damage`, `armor`, `damagePermille`, `attackSpeedPermille`, `moveSpeedPermille`, `lifestealPermille`, `meleeReflectionPermille`, `attackRange` and `castRange` (whole world units). Negative values come from rank parameters. Merged over `modifiers`. |
| `stun` | No orders, attacks, movement or casting; cancels an unreleased cast. |
| `silence` | No spellcasting; cancels an unreleased cast; blocks `blockedBySilence` procs. |
| `disarm` | No weapon attacks. |
| `itemBlocked` | No item use. |
| `taunt` | Hostile combat units attack the living status source, then resume orders. Latest taunt wins. Rejected on weaponless or non-hostile recipients. |
| `breakOnDamage` | Any damage removes the status (sleep). |
| `shield` | Finite absorb pool (after armor). |
| `onShieldDepleted` | `retain` (default) or `remove` the whole status when the pool empties. Requires a positive shield at every rank. The exhausting hit keeps its mitigation; overflow continues into later shields and health. |
| `manaShield` | `{damagePerMana 1–10, absorbPermille 1–1000}`: absorbs that share of damage, spending 1 mana per `damagePerMana` absorbed. |
| `immunity` | `spell` blocks `spell` damage; `physical` blocks every non-spell damage type. Checked before shields. |
| `spellImmunity` | `hostile` rejects operations from enemies; `all` rejects every spell operation, including friendly and self (unless the ability `piercesSpellImmunity`). Existing periodic damage is suppressed, not removed. |
| `controlImmunity` | 1–8 of `stun`, `root`, `silence`, `disarm`, `itemBlocked`, `moveSlow`, `attackSlow`, `taunt`: blocks incoming components and suppresses existing ones while active (their timers keep running). A control-only application that is fully blocked creates no status. |
| `ethereal` | Cannot attack with weapons and takes no non-spell damage; still visible, collidable and spell-targetable. |
| `damageTakenPermille` | Map of 1–16 damage type IDs to 0–5000 (1000 = unchanged). Strongest increase and strongest decrease per type combine once. |
| `periodic` | `{intervalTicks ≥1, damage, damageType}`: damage every interval, first tick one interval after application. |
| `barrier` | `{radius 1–16, arcDegrees 10–360}`: a field pane `radius` ahead of the holder, centred on its facing. Hostile weapon missiles whose path enters the pane's circle through its arc stop there without a hit; hostile shells burst on the pane instead. Shooters inside the circle shoot out; spells pass; a stunned holder's pane is down. |
| `concealment` | `{fadeTicks 0–400, breakOnAttack, breakOnCast, attackBonus (0)}`: hidden from enemies after the fade unless detected; allies see a faded model. `attackBonus` is added to the revealing attack. Area effects still hit concealed units. |
| `detectionRadius` | 1–4096: reveals concealed enemies within radius (needs ordinary sight). |
| `form` | `{asset?, scale 0.25–3 (1), opacity 0.1–1 (1), combatProfile?, movement?}`. `asset` is a model asset id (an asset with geometry). `combatProfile` is an armed unit definition that supplies weapon damage/range/timing/projectile. `movement: {locomotion: ground\|air, flightHeight 1–30 (air only)}` changes navigation, collision class and targeting; ground forces landing. Latest form wins; expiry reveals the previous/original form. Body size never changes. Units only. |
| `combatModifiers` | Same policies as the top-level field, active while the status lasts. |
| `stacking` | `{max 2–16, scope: source\|ability, lossOnDeathPermille?}`: each application adds a stack (to max) and refreshes the duration; numeric modifiers multiply by stacks. `source` keeps a stack count per caster; overlapping sources use the strongest value per modifier. Only plain `duration` (or `permanent`) statuses without form, periodic, shields, mana shield, combat modifiers, concealment, and not in aura abilities. |
| `sourceAttackBonus` | Flat bonus per stack to later primary weapon attacks from this status's source (same owner) against the holder, before armor. Requires `stacking.scope: source`. |
| `scale` | Lengthens the duration by a scale (D215, see scale). Timed lifetimes only. |
| `freezeCooldowns` | The holder's cooldowns do not run while it lasts (time dilation, a time-stop zone) (D215). |
| `fear` | The holder cannot act and runs straight away from the status's source at its own speed (D215). A stun to immunities (`controlImmunity: ["stun"]` blocks it). Not in auras. |
| `minimapHidden` | Enemies' minimaps leave the holder out (D215). |

D215 lifetimes and stacking: `lifetime: "permanent"` (amount 0, no `heroDuration`, no aura) is kept through the holder's death and revival and never expires; it may stack, and `stacking.lossOnDeathPermille` (0–1000) takes that share of its stacks (rounded up) at each death (souls lost). `concealment.regainTicks` (1–4000): an attack or cast that reveals the holder no longer ends the status; it hides again that many ticks after the last one (always-on invisibility). `periodic.scale` grows each pulse by a scale of the holder (`source: recipient` only): a curse dealing a share of what its holder lost since the last pulse is `{"source": "recipient", "stat": "damageTaken", "ticks": 160, "permille": 300}` on a 160-tick pulse.

Fixed `modifiers` keys (from item modifiers): `maxHp` ≥0, `maxMana` ≥0, `damage` −10000…10000, `armor` −1000…1000, `healthRegenPerSecond` ≥0, `manaRegenPerSecond` ≥0, `damagePermille` −1000…1000, `attackSpeedPermille` −800…1000, `moveSpeedPermille` −800…1000, `cooldownReductionPermille` 0–500, `lifestealPermille` 0–500 (ordinary attack damage only), `spellLifestealPermille` 0–500 (damage dealt other than by attacks heals the dealer, D209), `meleeReflectionPermille` 0–1000 (returns a share of hostile melee damage as spell damage), `rooted` (no movement), `controlImmune` (all control kinds), `invulnerable` (absorbs all damage), and (D212) `attackRange` −32…32 (world units more reach for a ranged weapon; melee reach stays), `castRange` −32…32 (world units more range for aimed spells and item uses), `areaPermille` −500…1000 (spell areas and recipient queries grow by that share). `healthRegenPerSecond` may go to −1000 on items and statuses: a drain that never takes health below 1. Ranked values must stay inside the same bounds (stacked maxima included). Raising `maxHp` does not heal; add a `heal` operation.

Application rules: control components, forms, concealment and ethereal apply only to units. A unit holds at most 32 spell statuses. Recipients behind spell immunity reject the whole operation.

Statuses are also how other units carry this ability's `triggers`: a trigger with `whileStatus` runs for whoever currently holds that status (see `runtime.md`).

## dispel

`{target, query?, filter?, amount, damageType, polarity: all|positive|negative}`. Removes every spell status with `dispel: true` and matching polarity (aura statuses and item statuses are untouched). If the recipient is a summoned unit hostile to the caster it also takes `amount` damage (use 0 for none). Event amount is the number of removed statuses.

## summon

| Field | Meaning |
|---|---|
| `target` | `caster`, `target` (the aim unit; for point aims the default area units) or `point` (once at the aim). With `query`, one group per selected recipient. Summon has no `filter`. |
| `amount` | Units per group, 0–8. |
| `definition` | Unit definition id or `{byRank}`; must be a unit definition (`units/`). |
| `durationTicks` | Omit for permanent; otherwise 1–144,000. |
| `replace` | Remove this caster's previous summons from this ability once a new unit is placed. |
| `radius` | 1–12: placement ring around the group centre. |
| `maxActive` | 1–128 living summons from this caster and ability (all ranks). |
| `endsWithCaster` | Remove them when the source dies, is removed or changes controller (cascades to their own linked summons). |
| `grants` | ≤8 template IDs applied to each created unit (bypassing spell immunity for that initial grant). |
| `corpses` | `{radius, relations ⊆ ally/enemy/neutral, filter?, order: nearest\|strongest, maxTargets}`: create one group per consumed visible corpse instead. `target` must be `caster` or `point`, no query, `amount × maxTargets ≤ 8`. |
| `line` | `true` (D215): the units stand evenly along the line from the caster toward the anchor, spanning `radius` world units (a wall: immobile blocker units, which paths go around). Not with corpses. |
| `endsWithChannel` | `true` (D215): the units go when the caster's channel of this cast ends, finished or interrupted (a ward kept while channelling). Needs `cast.channel`. |

Summons belong to the caster's owner (and neutral camp) and are flagged `summoned`. Creation checks only the hard unit limit, but a living summon's `supplyCost` then counts as used supply, so summon-only unit definitions normally have zero supply. Summoned units are ordinary unit definitions; add one under `units/` when needed (skill canopy-definitions). A group that cannot be placed consumes nothing and replaces nothing. A summoned unit with `grants` that carry triggers becomes a holder of those triggers (factories, death bursts).

## resurrect

`{target: caster|point, amount 1–8, corpses {radius, relations, filter?, order}, healthPermille 1–1000, manaPermille 0–1000, placementRadius 0–12, supply: require|allow-over-cap (require), ownership?: original|caster (original), durationTicks?, grants?}`. Raises up to `amount` visible corpses near the anchor with fresh entity IDs, keeping definition, progression and learned ranks (not inventory or statuses). `ownership: caster` + `durationTicks` makes temporary reanimated units (flagged summoned; leave no corpse). Corpses persist 2400 ticks; heroes, summons, mechanical and contained units leave none. `strongest` orders by level, then max health, distance, ID. `allow-over-cap` ignores supply, never the hard unit limit. As the first operation it needs a matching visible corpse in reach, or the cast is refused before its costs ("No corpses nearby"); a corpse summon likewise. No `query` or `filter`: the type has a `query` field but the rules reject it; select corpses with `corpses` (and its `filter`).

## revive

Only inside a `death` trigger without `executor`: `{id, target: "caster", amount (delay ticks ≥1), healthPermille 1–1000, manaPermille 0–1000, placementRadius 0–12, placementWaitTicks 0–1200 (400)}`. Schedules the same fallen hero to return at its death point with identity, items and progression. Blocked placement retries until the wait expires, then the hero stays fallen. Owner change cancels it. Pair with trigger `cooldownTicks` for a once-per-N rule. The `query` field parses but is rejected.

## split

`{id, target: "caster", amount (lifetime ticks), members [2–8 ranked unit refs], radius 1–12 (integer), returnHealthPermille?, returnManaPermille?, onAllLost: kill|return (kill)}`. Must be the only `onRelease` operation of a targeted self spell without delivery/channel/persistent. Members must be controllable, zero-supply, non-hero units, all placeable or the cast is rejected. The original unit is hidden and keeps identity, items, progression and supply; on expiry it returns at the first surviving member (list order). Omitted return fractions keep current pools.

## teleport

`{target, query?, filter?, amount (landing search radius 0–12), destination: point|caster|target, preserveOffset, behind?}`. `behind: true` (target destination, D215) lands past the target's back, opposite its facing. Moves each recipient unit to the destination (point needs point aim; target needs unit aim and follows the target's current position) with spatial clearance; `preserveOffset` keeps group formation relative to the caster. Clears movement/attack orders; other units' pending casts are cancelled. Units that cannot land stay. When a caster self-teleport is the first operation, a missing landing rejects the cast before costs.

## pull

`{target, query?, filter?, amount, toward: caster|target|point, minDistance (0, world units, to 32), away?, durationTicks?}`. Moves each living unit recipient `amount` hundredths of a world unit toward the anchor (the caster's current position, the aim unit's, or the aim point), never closer than `minDistance` and only onto ground its body could stand on (other bodies may crowd). `away: true` pushes away from the anchor instead (no minimum). The caster may be pulled toward anything but itself: one application of a large amount is a gust or a leap along the ground. It stops the recipient's route and swing; orders resume afterwards. Pair it with a `persistent` caster anchor and a short interval for a vortex. No event; bind the persistent `wave` or the operations around it.

`durationTicks` (amount, 1–400, D215) spreads the distance over that many ticks: the unit is set in motion (saved, `Links::motion`) and cannot act until it ends (a stun that immunity does not lift; its unreleased cast is cancelled). It follows a moving anchor (`toward: caster` drags to where the caster now stands), and stops early at `minDistance` or when the ground ahead is blocked. A hook's drag, a knock back, a leap or a dash: `{"op": "pull", "target": "target", "amount": 1600, "toward": "caster", "minDistance": 1.5, "durationTicks": 16}`.

## vision

`{id, target: point|caster|target, amount (lifetime), radius 1–64, ignoreTerrain, detectInvisible (false), endsWithCaster}`. Creates a fixed sensor at the anchor's position at creation (it does not follow units), sharing team sight and fog exploration. At most 256 active world sensors. Use with `targeting.visible: false` to scout unseen ground. The `query` field parses but is rejected: a vision is one sensor at its anchor.

## convert

`{target, query?, filter?, amount: 1, supply: require|allow-over-cap}`. Permanently transfers a living non-hero unit to the caster's owner, keeping identity, health, items, spells and statuses; orders and casts stop. A player destination requires the unit definition's `playerControl`. Use `controller`/`matches` conditions to restrict neutral levels.

## contain

`{id, target, query?, filter?, shareVision?, amount (max duration), lifetime: duration|untilDeath, capacity 1–8, digestion?: {intervalTicks 1–400, damage, damageType}}`. Holds non-hero units inside the source (untargetable, inactive, keeping owner and supply). `target: "caster"` needs a query (a carrier cannot hold itself). Expiry, carrier death/removal/conversion or `releaseContained` releases survivors nearby. Digestion damage uses the ordinary damage pipeline; digested units leave no corpse. `shareVision` lends the carrier's sight to the passenger's team.

## releaseContained

`{target, query?, filter?, amount: 1}`: the recipient is a carrier; releases all its passengers. For an "unload" button use a self spell with `target: "caster"`.

## illusion

`{target, query?, filter?, amount (images per recipient, 1–8), durationTicks, damageDealtPermille, damageTakenPermille, radius 0–16}` (D212). Creates images of each living unit recipient around it for the caster's owner: its definition, level, health, mana, items and script bonus, dealing and taking those shares of damage. Images cast nothing, use and buy no items, give no bounty or experience, vanish at their time or death (never kept fallen) and are no heroes to scripts. An image cannot be copied.

## replaceItem

`{target: "caster", amount: 1, into}` (D212): the item the caster carries whose abilities include this one becomes `into` (an item definition) in the same slot, keeping its charges. A toggle (an armlet) or a switch (boots of three attributes) is a cycle of items whose uses replace each other; the shop sells only the first.

## itemCharges

`{target: "caster", amount}` (D213): adds `amount` charges (to 1000) to the carried item whose abilities include this one, up to its `maxCharges`. Use it in a passive's trigger (`nearbyCast`, `nearbyDeath`, `kill`, …) to fill the item that holds it. A use reads them back with `scale: {"source": "item", "stat": "charges", "permille": …}` (the charges as it was released; permille to 1,000,000).

## courier

`{target: "caster", amount: 1, task: deliver | home}` (D214): `deliver` sends the caster (a unit with an inventory) to the nearest shop with a stash, where it takes its owner's stash, then to its owner's nearest hero to hand over what the hero has room for, then home; `home` walks it back to the nearest shop with a stash.

## removeStatus

`{target, query?, filter?, amount: 1, statuses: ["id", …]}` (D215): ends those statuses of this ability on each recipient (aura statuses stay). A debuff that ends when its holder kills: a `kill` trigger `whileStatus` with `{"op": "removeStatus", "target": "caster", "amount": 1, "statuses": ["hunger"]}` (in a status's trigger the caster is the holder). A "next attack" buff used up by the hit: the same in a `weaponHit` trigger.

## cooldown

`{target, query?, filter?, amount (ticks, to 144000), scope: ability | others}` (D215): takes `amount` ticks off the recipient's running cooldown of this ability (`ability`) or of all its other abilities and item uses (`others`: a refresher never refreshes itself); 144000 resets. The release has already started the spell's own cooldown, so a later operation can shorten it (a blow that resets on a kill: branch on a `result` condition with `stat: kills`).

## sacrifice

`{target, query?, filter?, amount: 1, record?}`: kills an owned, living, non-hero unit other than the caster (same camp for neutral casters), bypassing mitigation but respecting spell immunity; ordinary death, corpse and death triggers follow. Reward with a later operation scaled by its record.
