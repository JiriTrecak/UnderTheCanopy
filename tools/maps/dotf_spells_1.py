"""Defense of the Forest's forest heroes, part 1 (2026-11-22): Gorgemaw, Rime Moth, Rendhorn,
Scythe Dancer, Emberwing and Longshot. Writes each hero's four abilities
(abilities/heroes/<key>/), their effects (effects/heroes/<key>/), its text
(text/en/hero-<key>.json), the Sap Totem's ward units (units/summons/), and its kit
(tools/maps/dotf_heroes/<key>.json, read by defense_of_the_forest.forest_heroes()).

Numbers are Dota 2's (7.3x) for the hero each plays like (tools/maps/dotf_heroes.json):
distances at 70 Dota units a cell, time at 40 ticks a second, basics at four ranks and the
ultimate at three. Effects are graphs in the authoring nodes (dotf_spells_fx): flash, ring,
glow, sparks, motes, columns, flames, smoke, debris and beams, in the spell's palette.

    python3 tools/maps/dotf_spells_1.py            # every hero of this part
    python3 tools/maps/dotf_spells_1.py gorgemaw   # one hero
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from dotf_spells_fx import *  # noqa: E402,F403
from dotf_spells_lib import *  # noqa: E402,F403
import dotf_spells_lib as lib  # noqa: E402

H = 4.8        # a hero's height in metres (model height 1 at modelScale 4.8)
CHEST = 2.4
OVERHEAD = 5.4


def E(hero, name, title, ticks, graphs, legacy=(), loop=False, description=''):
    return effect(effect_id(hero, name), title, description, ticks, graphs, legacy, loop)


def kit(body, base, combat, speed, scale, attributes, hero, abilities, ai, presentation=None):
    k = {'body': body, 'base': base, 'combat': combat, 'speed': speed, 'modelScale': scale,
         'attributes': attributes, 'abilities': [ability_id(hero, a) for a in abilities],
         'ai': {ability_id(hero, a): v for a, v in ai.items()}}
    if presentation:
        k['presentation'] = presentation
    return k


def attrs(primary, s, a, i):
    return {'primary': primary, 'str': list(s), 'agi': list(a), 'int': list(i)}


def ai(interval=20, preference='enemy', threat=None):
    out = {'preference': preference, 'intervalTicks': interval}
    if threat:
        out['threatRadius'] = threat
    return out


MELEE = {'range': 0.4}


def ranged(rng, speed, windup, recovery=12):
    return {'range': rng, 'projectile': {'speed': int(round(speed))},
            'attack': {'windupTicks': windup, 'recoveryTicks': recovery, 'rangeBuffer': 0.375}}


# =======================================================================================
# Gorgemaw (plays like Pudge): Thorn Hook, Fester, Thick Hide, Gulp.
# =======================================================================================
def gorgemaw():
    h = 'gorgemaw'
    e = lambda n: effect_id(h, n)  # noqa: E731
    length = cells(1300)
    abilities = {
        'thorn-hook': {
            'activation': 'targeted',
            'delivery': {'kind': 'line', 'speed': cells(1450), 'length': length, 'width': 1.0, 'maxTargets': 1},
            'ranks': ranks_of({'damage': [90, 180, 270, 360], 'mana': [110, 120, 130, 140],
                               'cooldown': [ticks(18), ticks(16), ticks(14), ticks(12)]}),
            'targeting': targeting('point', ['enemy', 'ally'], length),
            'cast': cast(20, 44, rp('mana'), rp('cooldown')),
            'onRelease': [{'op': 'branch', 'condition': enemy_is(),
                           'then': [damage(rp('damage')),
                                    status('hooked', 30, stun=True, dispel=False),
                                    {'op': 'pull', 'target': 'target', 'amount': round(length * 100), 'toward': 'caster',
                                     'minDistance': 2.2, 'durationTicks': 30}],
                           'else': [status('hauled', 30, polarity='positive', dispel=False),
                                    {'op': 'pull', 'target': 'target', 'amount': round(length * 100), 'toward': 'caster',
                                     'minDistance': 2.2, 'durationTicks': 30}]}],
            'presentation': {'animations': anims('hook', fallback='attack'), 'push': 3, 'effects': [
                bind('throw', e('hook-throw'), 'released', 'caster'),
                bind('flight', e('hook-flight'), 'projectile', 'caster', delivery=True),
                bind('catch', e('hook-catch'), 'impact', 'target'),
                bind('drag', e('hook-drag'), 'statusApplied', status='hooked', lasting=True),
                bind('haul', e('hook-drag'), 'statusApplied', status='hauled', lasting=True)]}},
        'fester': {
            'activation': 'targeted',
            'persistent': {'durationTicks': 144000, 'intervalTicks': 20, 'anchor': 'caster', 'endsWithCaster': True,
                           'toggle': True},
            'ranks': ranks_of({'damage': [15, 30, 45, 60], 'slow': [-200, -240, -280, -320]}),
            'targeting': targeting('self', ['ally']),
            'cast': cast(0, 4),
            'onRelease': [
                status('festering', 30, target='caster', polarity='positive', dispel=False, lifetime='instance'),
                damage(rp('damage'), target='caster'),
                damage(rp('damage'), query=query(cells(250), maxTargets=32)),
                status('rotting', 30, query=query(cells(250), maxTargets=32), lifetime='instance',
                       rankedModifiers={'moveSpeedPermille': rp('slow')})],
            'presentation': {'animations': anims('cast', release='cast', recover='idle', fallback='idle'), 'effects': [
                bind('cloud', e('fester-cloud'), 'statusApplied', status='festering', lasting=True),
                bind('sting', e('fester-sting'), 'damaged', 'target')]}},
        'thick-hide': dict(passive_shell(), **{
            'ranks': ranks_of({'resist': [920, 880, 840, 800], 'flesh': [26, 35, 44, 53]}),
            'innate': [status('hide', 0, target='caster', polarity='positive', dispel=False, lifetime='untilDeath',
                              damageTakenPermille={'spell': rp('resist')})],
            'triggers': [{'id': 'feast', 'event': 'nearbyDeath', 'radius': cells(450), 'operations': [
                status('flesh', 0, target='caster', polarity='positive', dispel=False, lifetime='permanent',
                       stacking={'max': 16, 'scope': 'ability'}, rankedModifiers={'maxHp': rp('flesh')}),
                {'op': 'heal', 'target': 'caster', 'amount': rp('flesh')}]}],
            'presentation': {'animations': anims('idle'), 'effects': [
                bind('feast', e('thick-hide-feast'), 'statusApplied', status='flesh')]}}),
        'gulp': {
            'activation': 'targeted',
            'ranks': ranks_of({'damage': [40, 50, 60], 'str': [250, 375, 500], 'mana': [100, 130, 170],
                               'cooldown': [ticks(30), ticks(25), ticks(20)]}),
            'targeting': targeting('unit', ['enemy'], 3),
            'cast': cast(12, 12, rp('mana'), rp('cooldown'), channel={'waves': 6, 'intervalTicks': 20, 'tetherRange': 5}),
            'onRelease': [
                status('gulped', 22, stun=True, dispel=False),
                damage(rp('damage'), scale={'source': 'mapStat', 'of': 'caster', 'stat': 'str', 'permille': rp('str')}),
                {'op': 'pull', 'target': 'target', 'amount': 60, 'toward': 'caster', 'minDistance': 1.8, 'durationTicks': 10}],
            'presentation': {'animations': anims('gulp', recover='idle', channel='gulp', fallback='cast'), 'push': 2, 'effects': [
                bind('snap', e('gulp-snap'), 'released', 'target'),
                bind('maw', e('gulp-maw'), 'released', 'target', delivery=True),
                bind('bite', e('gulp-bite'), 'damaged', 'target')]}},
    }

    hook_tip = (1.7, 1.45, 1.25)
    effects = [
        E(h, 'hook-throw', 'Thorn Hook: throw', 24, [
            shock('whirl', SILK, 5.0, y=1.8, t=0.3, tex='ring-wispy', shift=(0, 0.1, 1.2)),
            layer('dust', 'Dust', burst(6), life(0.6, 0.9), at(0.4, 'ring', radius=1.0),
                  launch('outward', (3, 6)), physics(1.0, 2.5), size([(0, 0.5), (1, 1.2)], 1.6, 2.4),
                  spin(0, 360, -40, 40), ('flipbook', {'first': 14, 'last': 63}),
                  colour(matter(DUST, 0.4)), board('fire-smoke', blend='alpha', soft=0.6)),
        ], [sound('whoosh', 'asset.audio.combat.blade-2', 0.5, 0.7)]),
        E(h, 'hook-flight', 'Thorn Hook: flight', 40, [
            layer('glow', 'Head glow', stream(16), life(0.15, 0.25), at(1.6), size(FLAT, 3.2, 3.8),
                  colour(soft((0.9, 0.75, 0.7), 0.3), 0.5, 0.7, (0, 0.1, 0.8)), board('soft-dot-wide')),
            layer('head', 'Hook head', stream(24), life(0.12, 0.2), at(1.6), size([(0, 0.6), (0.3, 1.0), (1, 0.8)], 2.6, 3.2),
                  colour(hot(hook_tip, 0.2), 1.0, 1.4, (0, 0.1, 1.6)), spin(), board('star-glint')),
            layer('core', 'Barb', stream(30), life(0.08, 0.12), at(1.6), size(FLAT, 0.9),
                  colour(hold((1.8, 1.2, 0.9))), board('soft-dot-tight')),
            layer('silk', 'Silk line', stream(90), life(0.55, 0.7), at(1.6), size([(0, 1.0), (1, 0.7)], 0.7),
                  colour([(0, [1.6, 1.5, 1.4, 1.0]), (0.7, [1.1, 1.05, 1.0, 0.8]), (1, [0.5, 0.5, 0.5, 0])], 1.3, 1.3, (0, 0.05, 0.6)),
                  ribbon(WAKE)),
            layer('glints', 'Shed glints', stream(30), life(0.4, 0.8), at(1.6, 'sphere', radius=0.3),
                  launch('random', (0.3, 1.5)), physics(0.5, 2.0), size(TWINKLE, 0.25, 0.45),
                  colour(soft(SILK, 0.15), 1.0, 3.0, (0, 0.1, 1.0)), spin(), board('star-glint')),
            layer('drips', 'Drips', stream(10), life(0.4, 0.6), at(1.5), launch('random', (0.2, 1.0)), physics(-18),
                  size(FLAT, 0.22, 0.32, stretch=0.03), colour(matter(BLOOD, 0.9)),
                  board('soft-dot-tight', blend='alpha', facing='velocity')),
        ]),
        E(h, 'hook-catch', 'Thorn Hook: catch', 80, [
            flash('flash', (1.8, 0.5, 0.35), 4.5, y=CHEST, t=0.25),
            shock('ring', CRIMSON, 5.0, t=0.4, shift=(0, 0.2, 2.0)),
            splash('blood', 30, y=CHEST, speed=(6, 12)),
            splat('splat', 3.6),
            debris('bits', 5, c=(0.32, 0.08, 0.07), y=CHEST),
            sparks('barbs', SILK, 14, (8, 14), (0.2, 0.4), y=CHEST),
        ], [sound('bite', 'asset.audio.combat.bite-2', 0.9)]),
        E(h, 'hook-drag', 'Thorn Hook: drag', 8, [
            layer('line', 'Silk line', burst(28), life(0.26), beam(0.25, 1.5, 1.2, 0.04, ends=(1.6, 0.8)),
                  size(FLAT, 0.5), colour(hold((1.5, 1.45, 1.35), 1.0, 0.1, 0.9), 1.1), ribbon(WAKE)),
            layer('beads', 'Dew beads', burst(10), life(0.26), beam(0.25, 1.5, 1.2, 0.04, ends=(1.6, 0.8)),
                  size(TWINKLE, 0.45, 0.7), colour(hold(SILK, 0.9, 0.05, 0.95), 0.8, 1.6, (0, 0.1, 0.8)), board('star-glint')),
            layer('drip', 'Blood drip', stream(14), life(0.4, 0.7), at(CHEST, 'sphere', radius=0.6),
                  launch('random', (0.2, 1.5)), physics(-20), size(FLAT, 0.25, 0.4, stretch=0.03),
                  colour(matter(BLOOD, 0.9)), board('soft-dot-tight', blend='alpha', facing='velocity')),
            layer('drag', 'Dragged dust', stream(12), life(0.5, 0.8), at(0.3, 'disc', radius=0.8),
                  launch('up', (0.5, 1.5)), physics(0.5, 1.5), size([(0, 0.5), (1, 1.2)], 1.2, 2.0),
                  ('flipbook', {'first': 14, 'last': 63}), colour(matter(DUST, 0.35)),
                  board('fire-smoke', blend='alpha', soft=0.6)),
        ], loop=True),
        E(h, 'fester-cloud', 'Fester: rot cloud', 80, [
            layer('haze', 'Rot haze', stream(8), life(2.0, 2.6),
                  ('shape', {'shape': 'cylinder', 'radius': 3.0, 'inner': 0.3, 'height': 0.8, 'offset': [0, 0.6, 0], 'follow': 'emitter'}),
                  launch('up', (0.2, 0.6)), turbulence(1.0, 2.5, 0.5), size([(0, 0.4), (0.3, 1.0), (1, 1.3)], 3.0, 5.0),
                  spin(0, 360, -20, 20), ('flipbook', {'first': 14, 'last': 63}),
                  colour(matter((0.12, 0.05, 0.1), 0.7, 0.25, (0.08, 0.05, 0.07))), board('fire-smoke', blend='alpha', soft=1.2)),
            layer('gas', 'Rot gas', stream(6), life(1.6, 2.2),
                  ('shape', {'shape': 'cylinder', 'radius': 2.8, 'inner': 0.2, 'height': 0.6, 'offset': [0, 0.8, 0], 'follow': 'emitter'}),
                  launch('up', (0.2, 0.6)), turbulence(1.2, 2.0, 0.6), size([(0, 0.4), (0.3, 1.0), (1, 1.3)], 3.0, 4.5),
                  spin(0, 360, -25, 25), ('flipbook', {'first': 14, 'last': 63}),
                  colour(soft((0.55, 0.14, 0.5), 0.35), 0.35, 0.55, (0, 0.2, 0.4)), board('fire-smoke', soft=1.2)),
            layer('rim', 'Rot edge', stream(0.8), life(2.6, 3.0), at(0.35, follow='emitter'), size([(0, 0.95), (1, 1.02)], 7.6),
                  colour(hold((0.75, 0.25, 0.8), 0.55, 0.25, 0.7), 0.6, 0.8, (0, 0.2, 0.6)), spin(0, 360, 20), ground('ring-wispy', 0.5)),
            layer('spores', 'Spores', stream(22), life(1.4, 2.2),
                  ('shape', {'shape': 'cylinder', 'radius': 3.2, 'height': 1.2, 'offset': [0, 0.4, 0], 'follow': 'emitter'}),
                  launch('up', (0.3, 1.2)), physics(0.6, 1.0), turbulence(2.0, 1.5, 1.0), size(TWINKLE, 0.18, 0.4),
                  colour(soft(ROT, 0.25), 1.0, 3.0, (0, 0.2, 1.4)), board('pin-dot')),
            layer('flies', 'Flies', stream(16), life(1.6, 2.6),
                  ('shape', {'shape': 'cylinder', 'radius': 2.4, 'inner': 0.5, 'height': 1.5, 'offset': [0, 1.6, 0], 'follow': 'emitter'}),
                  orbit(140, 280), turbulence(3.0, 1.0, 2.0), size(FLAT, 0.25, 0.35),
                  colour(matter((0.03, 0.02, 0.03), 0.95)), board('pin-dot', blend='alpha')),
        ], loop=True),
        E(h, 'fester-sting', 'Fester: sting', 24, [
            layer('puff', 'Puff', burst(3), life(0.5, 0.8), at(1.5, 'sphere', radius=0.5), launch('random', (0.5, 1.5)),
                  size([(0, 0.5), (1, 1.2)], 1.2, 1.8), ('flipbook', {'first': 14, 'last': 63}),
                  colour(matter((0.25, 0.1, 0.22), 0.4)), board('fire-smoke', blend='alpha', soft=0.5)),
            sparks('sting', ROT, 5, (2, 4), (0.3, 0.5), y=1.5, g=1.0, w=(0.2, 0.3), stretch=0.0, bright=(1, 2)),
        ]),
        E(h, 'thick-hide-feast', 'Thick Hide: feast', 60, [
            flash('flash', CRIMSON, 5.0, y=CHEST, t=0.3, tex='soft-dot-wide', shift=(0, 0.2, 1.5)),
            shock('ring', CRIMSON, 7.0, t=0.5, tex='ring-thick'),
            column('rise', (1.6, 0.35, 0.3), 40, 0.4, r=1.0, speed=(6, 12), t=(0.4, 0.6), w=(0.8, 1.4), stretch=0.25, rise=6, tex='soft-beam'),
            motes('motes', (1.6, 0.4, 0.35), 40, 0.4, y=CHEST, r=1.6, rise=3.0),
        ]),
        E(h, 'gulp-snap', 'Gulp: maw snaps', 60, [
            flash('glare', (1.8, 0.3, 0.25), 9.0, y=0.6, t=0.45, tex='soft-dot-wide', shift=(0, 0.2, 1.4)),
            layer('maw', 'Closing maw', burst(1), life(0.45), at(0.4), size([(0, 1.0), (0.85, 0.25), (1, 0.15)], 11.0),
                  colour(late((1.6, 0.22, 0.2)), 1.3, 1.3, (0, 0.25, 2.5)), spin(), ground('ring-thick', 0.5)),
            layer('jaws', 'Fangs closing', burst(24), life(0.4, 0.44), ('shape', {'shape': 'ring', 'radius': 5.0, 'height': 0.2, 'offset': [0, 0.8, 0]}),
                  launch('outward', (-12, -10)), size([(0, 0.6), (0.7, 1.0), (1, 0.5)], 1.8, 2.4),
                  colour(late((1.9, 1.7, 1.6)), 1.0, 1.6, (0, 0.1, 1.8)), board('soft-beam-thin', facing='axis', axis=(0, 1, 0))),
            layer('drawn', 'Drawn in', burst(60), life(0.4, 0.45), at(1.8, 'sphere', radius=5.0, inner=0.6),
                  launch('outward', (-13, -10)), size([(0, 0.5), (0.6, 1.0), (1, 0.4)], 0.5, 0.9, stretch=0.04),
                  colour(late((1.6, 0.3, 0.3)), 1.0, 4.0, (0, 0.2, 2.5)), board('pin-dot', facing='velocity')),
            flash('chomp', (1.8, 0.35, 0.3), 8.0, y=CHEST, t=0.28, time=0.42),
            shock('shut', CRIMSON, 7.0, t=0.4, time=0.42, tex='ring-thick'),
            splash('spray', 30, y=CHEST, speed=(6, 12), time=0.42),
        ], [light('light', '#ff4030', 10.0, 2.0, 16.0, 16, 14), sound('crunch', 'asset.audio.combat.bite-4', 1.0, 0.8, 16)]),
        E(h, 'gulp-maw', 'Gulp: held in the maw', 240, [
            held('pit', 'Dark maw', (0.06, 0.0, 0.02), 8.0, y=0.15, t=1.4, tex=VFX + 'vortex', alpha=0.85, blend='alpha',
                 spin_speed=-70, follow=None, shift=(0, 0, 0)),
            held('flesh', 'Maw flesh', (0.42, 0.01, 0.04), 7.8, y=0.2, t=1.0, tex=VFX + 'blast-ring', alpha=0.95, blend='alpha',
                 spin_speed=60, follow=None, shift=(0, 0, 0)),
            held('swirl', 'Swallowing swirl', (1.4, 0.2, 0.22), 6.0, y=0.25, t=0.7, tex='swirl', alpha=0.8, bright=0.35,
                 spin_speed=-260, follow=None, shift=(0, 0.25, 1.0)),
            held('lip', 'Maw edge', (1.7, 0.14, 0.12), 7.0, y=0.3, t=0.8, tex='ring-clean', alpha=1.0, bright=1.0,
                 spin_speed=90, follow=None, shift=(0, 0.3, 2.0)),
            layer('fangs', 'Fangs', stream(36), life(0.55, 0.75), ('shape', {'shape': 'ring', 'radius': 3.5, 'height': 0.1, 'offset': [0, 0.9, 0]}),
                  orbit(40, 60), size([(0, 0.2), (0.25, 1.0), (0.8, 1.0), (1, 0.3)], 2.0, 2.8),
                  colour([(0, [0, 0, 0, 0]), (0.25, [1.8, 1.6, 1.5, 1]), (0.8, [1.4, 0.5, 0.45, 0.8]), (1, [0.5, 0.05, 0.05, 0])], 0.9, 1.4, (0, 0.1, 1.2)),
                  board('soft-beam-thin', facing='axis', axis=(0, 1, 0))),
            layer('rain', 'Blood rain', stream(30), life(0.5, 0.8), at(3.6, 'sphere', radius=1.2), launch('random', (1, 4)),
                  physics(-22), size(FLAT, 0.35, 0.55, stretch=0.04), colour(matter(BLOOD, 0.95)),
                  board('soft-dot-tight', blend='alpha', facing='velocity')),
            layer('pull', 'Drawn motes', stream(60), life(0.6, 0.9), at(1.2, 'ring', radius=4.0, inner=0.8),
                  launch('outward', (-6, -4)), orbit(-140, -80), size(TWINKLE, 0.3, 0.6),
                  colour(late((1.6, 0.3, 0.3)), 1.0, 4.0, (0, 0.2, 2.2)), board('pin-dot')),
            layer('slaver', 'Slaver', stream(16), life(0.5, 0.8), at(3.2, 'sphere', radius=0.8), launch('random', (0.2, 1.0)),
                  physics(-16), size(FLAT, 0.25, 0.4, stretch=0.04), colour(matter((0.3, 0.12, 0.24), 0.8)),
                  board('soft-dot-tight', blend='alpha', facing='velocity')),
        ], [dict(light('light', '#ff3828', 9.0, 1.5, 10.0, 240), sustain=True)]),
        E(h, 'gulp-bite', 'Gulp: bite', 60, [
            layer('jaws', 'Jaws shut', burst(1), life(0.22), at(0.4), size([(0, 1.0), (0.8, 0.2), (1, 0.15)], 8.0),
                  colour(late((1.7, 0.25, 0.2)), 1.2, 1.2, (0, 0.25, 2.5)), spin(), ground('ring-thick', 0.5)),
            layer('teeth', 'Fangs', burst(18), life(0.2, 0.24), ('shape', {'shape': 'ring', 'radius': 3.6, 'height': 0.2, 'offset': [0, 1.0, 0]}),
                  launch('outward', (-16, -13)), size([(0, 0.6), (0.6, 1.0), (1, 0.6)], 1.8, 2.6),
                  colour(late((2.0, 1.8, 1.7)), 1.0, 1.5, (0, 0.1, 2.0)), board('soft-beam-thin', facing='axis', axis=(0, 1, 0))),
            flash('flash', (1.8, 0.35, 0.3), 5.5, y=CHEST, t=0.25, time=0.18),
            shock('snap', CRIMSON, 6.0, y=0.4, t=0.35, tex='ring-clean', time=0.18),
            splash('spray', 40, y=CHEST + 0.4, speed=(6, 13), angle=55, w=(0.45, 0.85), time=0.18),
            sparks('drops', (1.6, 0.15, 0.1), 24, (5, 11), (0.4, 0.7), y=CHEST, g=-22, drag=0.8, w=(0.3, 0.5), time=0.18,
                   bright=(1.0, 3.0), shift=(0, 0.25, 1.5)),
            debris('chunks', 5, c=(0.35, 0.06, 0.06), y=CHEST, speed=(4, 8), time=0.18),
            splat('splat', 2.6, t=2.5, alpha=0.6, time=0.18),
        ], [light('light', '#ff4030', 8.0, 2.0, 14.0, 10, 7), sound('crunch', 'asset.audio.combat.bite-3', 0.8, 0.9, 7)]),
    ]
    text = {
        f'unit.lanes.{h}.name': 'Gorgemaw',
        f'unit.lanes.{h}.description': 'Butcher. Hooks prey from afar and chews it whole.',
        ability_id(h, 'thorn-hook') + '.name': 'Thorn Hook',
        ability_id(h, 'thorn-hook') + '.description': 'Hurls a hook that drags the first unit hit back. Enemies take 90/180/270/360 damage.',
        ability_id(h, 'fester') + '.name': 'Fester',
        ability_id(h, 'fester') + '.description': 'Toggle. A rot cloud burns Gorgemaw and nearby enemies for 30/60/90/120 a second and slows them.',
        ability_id(h, 'thick-hide') + '.name': 'Thick Hide',
        ability_id(h, 'thick-hide') + '.description': 'Takes 8/12/16/20% less spell damage. Each enemy hero dying nearby adds 26/35/44/53 health for good.',
        ability_id(h, 'gulp') + '.name': 'Gulp',
        ability_id(h, 'gulp') + '.description': 'Holds an enemy and chews it for 3 seconds: 80/100/120 damage a second, more with strength.',
    }
    k = kit('unit.ants.marshal', [23, 0], dict(MELEE, attack={'windupTicks': 20, 'recoveryTicks': 14, 'rangeBuffer': 0.3}),
            7.5, 4.8, attrs('str', (25, 3.0), (14, 1.5), (16, 1.8)), h,
            ['thorn-hook', 'fester', 'thick-hide', 'gulp'],
            {'thorn-hook': ai(20), 'fester': ai(20, threat=4), 'thick-hide': ai(40), 'gulp': ai(20)})
    return abilities, effects, text, k, {}


# =======================================================================================
# Rime Moth (plays like Crystal Maiden): Hoarfrost, Frost Snare, Dewfall, Snowfall.
# =======================================================================================
def rime_moth():
    h = 'rime-moth'
    e = lambda n: effect_id(h, n)  # noqa: E731
    nova = cells(425)
    field = cells(810)
    abilities = {
        'hoarfrost': {
            'activation': 'targeted',
            'ranks': ranks_of({'damage': [130, 170, 210, 260], 'slow': [-200, -300, -400, -500],
                               'drag': [-200, -300, -400, -500], 'mana': [115, 135, 155, 175],
                               'cooldown': [ticks(11), ticks(10), ticks(9), ticks(8)]}),
            'targeting': targeting('point', ['enemy'], cells(700), radius=nova),
            'cast': cast(14, 20, rp('mana'), rp('cooldown')),
            'onRelease': [damage(rp('damage')),
                          status('chilled', ticks(4.5), rankedModifiers={'moveSpeedPermille': rp('slow'),
                                                                         'attackSpeedPermille': rp('drag')})],
            'presentation': {'animations': anims('cast', recover='idle', fallback='attack'), 'effects': [
                bind('burst', e('hoarfrost-burst'), 'released', 'target'),
                bind('chill', e('chilled'), 'statusApplied', status='chilled', lasting=True)]}},
        'frost-snare': {
            'activation': 'targeted',
            'ranks': ranks_of({'hold': [60, 80, 100, 120], 'bite': [17, 19, 20, 21], 'mana': [140, 145, 150, 155],
                               'cooldown': [ticks(9), ticks(8), ticks(7), ticks(6)]}),
            'targeting': targeting('unit', ['enemy'], cells(550)),
            'cast': cast(14, 18, rp('mana'), rp('cooldown')),
            'onRelease': [status('snared', ticks(10), heroDuration=rp('hold'), modifiers={'rooted': True}, disarm=True,
                                 periodic={'intervalTicks': 10, 'damage': rp('bite'), 'damageType': 'spell'})],
            'presentation': {'animations': anims('snare', recover='idle', fallback='cast'), 'effects': [
                bind('bolt', e('frost-snare-bolt'), 'released', 'target'),
                bind('burst', e('frost-snare-burst'), 'statusApplied', status='snared'),
                bind('held', e('frost-snared'), 'statusApplied', status='snared', lasting=True)]}},
        'dewfall': dict(passive_shell(), **{
            'aura': {'radius': 4096, 'meleeOnly': False},
            'targeting': targeting('self', ['ally'], filter_={'heroes': True}),
            'ranks': ranks_of({'regen': [1, 1, 2, 2]}),
            'onRelease': [status('dew', 1, polarity='positive', dispel=False,
                                 rankedModifiers={'manaRegenPerSecond': rp('regen')})],
            'presentation': {'animations': anims('idle'), 'effects': [
                bind('dew', e('dewfall'), 'statusApplied', status='dew', lasting=True)]}}),
        'snowfall': {
            'activation': 'targeted',
            'ranks': ranks_of({'blast': [23, 37, 55], 'mana': [200, 400, 600],
                               'cooldown': [ticks(110), ticks(100), ticks(90)]}),
            'targeting': targeting('self', ['ally']),
            'cast': cast(12, 12, rp('mana'), rp('cooldown'), channel={'waves': 64, 'intervalTicks': 6}),
            'onRelease': [
                status('snowbound', 10, query=query(field, maxTargets=64),
                       modifiers={'moveSpeedPermille': -300, 'attackSpeedPermille': -600}),
                damage(rp('blast'), query=query(field, order='random', maxTargets=1))],
            'presentation': {'animations': anims('channel', recover='idle', channel='channel', fallback='cast'), 'effects': [
                bind('field', e('snowfall-field'), 'released', 'caster', delivery=True),
                bind('blast', e('snowfall-blast'), 'damaged', 'target'),
                bind('chill', e('chilled'), 'statusApplied', status='snowbound', lasting=True)]}},
    }
    effects = [
        E(h, 'hoarfrost-burst', 'Hoarfrost: burst', 80, [
            shade('shade', 14.0, t=1.6, alpha=0.45, c=(0.01, 0.03, 0.08)),
            flash('flash', FROST_WHITE, 9.0, y=1.5, t=0.25),
            layer('star', 'Frost star', burst(1), life(0.45), at(0.4), size([(0, 0.3), (0.1, 1.0), (1, 1.1)], 9.0),
                  colour(hot(FROST_WHITE, 0.08), 1.0, 1.0, (0, 0.2, 2.0)), spin(), ground('burst-flash', 0.4)),
            shock('shock', FROST_WHITE, 12.5, t=0.45, shift=(0, 0.2, 3.0)),
            decal('frost', FROST, 12.0, t=1.8, tex='ring-wispy', shift=(0, 0.25, 1.2)),
            layer('crown', 'Crystal crown', burst(16), life(0.7, 1.0), at(0.0, 'ring', radius=5.4, inner=0.92),
                  size([(0, 0.2), (0.08, 1.0), (0.7, 0.9), (1, 0.0)], 1.8, 2.8),
                  colour(hot((0.8, 1.3, 2.0), 0.08, 0.6, 0.4), 0.8, 1.2, (0, 0.2, 1.2)), board('soft-beam', facing='axis', axis=(0, 1, 0))),
            layer('shards', 'Ice shards', burst(44), life(0.5, 0.9), at(0.2, 'disc', radius=5.0),
                  launch('cone', (7, 13), 25), physics(-10, 1.5), size([(0, 0.3), (0.1, 1.0), (1, 0.0)], 1.0, 1.8, stretch=0.1),
                  colour(hot(FROST_WHITE, 0.08), 1.0, 3.0, (0, 0.2, 2.5)), board('soft-beam-thin', facing='velocity')),
            layer('mist', 'Cold mist', burst(12), life(1.2, 1.8), at(0.6, 'disc', radius=4.5), launch('outward', (1, 3)),
                  physics(0.3, 1.2), size([(0, 0.5), (1, 1.2)], 3.5, 5.5), spin(0, 360, -20, 20),
                  ('flipbook', {'first': 14, 'last': 63}), colour(matter((0.78, 0.88, 1.0), 0.5)),
                  board('fire-smoke', blend='alpha', soft=1.0)),
            motes('snow', FROST_WHITE, 0, 0, t=(1.0, 2.0), y=1.0, r=5.5, rise=0.6, n=60, shape='disc', inner=0.0,
                  w=(0.4, 0.8), tex='star-glint'),
        ], [light('light', '#9fd8ff', 13.0, 2.0, 16.0, 18), sound('crack', 'asset.audio.spells.frost-impact', 0.9)]),
        E(h, 'chilled', 'Chilled', 40, [
            layer('frost', 'Frost glints', stream(10), life(0.6, 1.0),
                  ('shape', {'shape': 'cylinder', 'radius': 1.0, 'height': 3.0, 'offset': [0, 0.6, 0], 'follow': 'emitter'}),
                  launch('random', (0.1, 0.4)), physics(-0.8), size(TWINKLE, 0.25, 0.45),
                  colour(soft(FROST_WHITE, 0.2), 1.0, 2.5, (0, 0.2, 1.2)), spin(), board('star-glint')),
            layer('base', 'Frost ring', stream(0.8), life(1.6, 2.0), at(0.3, follow='emitter'), size([(0, 0.9), (1, 1.0)], 3.2),
                  colour(hold(FROST, 0.5, 0.2, 0.7), 0.6, 0.8, (0, 0.2, 0.6)), spin(0, 360, 30), ground('ring-wispy', 0.4)),
            layer('mist', 'Cold breath', stream(3), life(1.0, 1.4), at(0.4, 'disc', radius=0.8, follow='emitter'),
                  launch('up', (0.1, 0.4)), size([(0, 0.5), (1, 1.2)], 1.6, 2.6), ('flipbook', {'first': 14, 'last': 63}),
                  colour(matter((0.75, 0.85, 0.95), 0.25)), board('fire-smoke', blend='alpha', soft=0.8)),
        ], loop=True),
        E(h, 'frost-snare-bolt', 'Frost Snare: bolt', 20, [
            layer('streak', 'Frost streak', burst(24), life(0.35), beam(0.3, 2.0, 2.0, 0.08, ends=(1.5, 0.8)),
                  size([(0, 1.0), (0.5, 0.8), (1, 0.0)], 0.7), colour(hot(FROST_WHITE, 0.1), 1.2, 1.2, (0, 0.2, 2.0)), ribbon(WAKE)),
            layer('glints', 'Glints', burst(30), life(0.3, 0.6), beam(0.0, 1.0, 1.0, 0.5, ends=(1.5, 0.8)),
                  size(TWINKLE, 0.3, 0.6), colour(hot(FROST_WHITE, 0.1), 1.0, 3.0, (0, 0.2, 2.0)), spin(), board('star-glint')),
        ]),
        E(h, 'frost-snare-burst', 'Frost Snare: ice erupts', 60, [
            flash('flash', FROST_WHITE, 6.0, y=1.4, t=0.25),
            shock('ring', FROST_WHITE, 5.0, t=0.35, tex='ring-clean'),
            layer('spikes', 'Ice spikes', burst(16), life(0.5, 0.7), at(0.0, 'ring', radius=1.4, inner=0.8),
                  launch('cone', (7, 11), 25), physics(0, 5.0), size([(0, 0.2), (0.1, 1.0), (1, 0.6)], 0.8, 1.4, stretch=0.2),
                  colour(hot(FROST_WHITE, 0.1), 1.0, 2.5, (0, 0.2, 2.0)), board('soft-beam', facing='velocity')),
            sparks('shatter', FROST_WHITE, 24, (8, 14), (0.3, 0.6), y=1.2, g=-14),
        ], [sound('crack', 'asset.audio.spells.frost-impact', 0.8, 1.15)]),
        E(h, 'frost-snared', 'Frost Snare: held', 40, [
            held('prison', 'Ice prison', (0.6, 0.95, 1.5), 3.0, t=1.0, rate=14, tex='soft-beam', facing='camera', alpha=0.9, bright=0.8,
                 shape=at(1.2, 'ring', radius=1.3, inner=1.0, follow='emitter')),
            held('heart', 'Cold heart', FROST, 4.2, y=1.4, t=0.8, tex='soft-dot-wide', facing='camera', alpha=0.6, bright=0.45,
                 shift=(0, 0.2, 0.4)),
            held('floor', 'Frozen ground', FROST, 3.6, t=1.2, tex='ring-thick', alpha=0.8, bright=0.7),
            held('rime', 'Rime', FROST_WHITE, 3.0, t=1.4, tex='bloom-sigil', alpha=0.6, bright=0.4, spin_speed=15),
            layer('glints', 'Glints', stream(12), life(0.6, 1.0), at(1.4, 'sphere', radius=1.2, follow='emitter'),
                  size(TWINKLE, 0.25, 0.45), colour(soft(FROST_WHITE, 0.2), 1.0, 3.0, (0, 0.2, 1.4)), spin(), board('star-glint')),
        ], loop=True),
        E(h, 'dewfall', 'Dewfall', 80, [
            layer('dew', 'Rising dew', stream(3), life(1.2, 1.8), at(0.3, 'disc', radius=0.9, follow='emitter'),
                  launch('up', (0.5, 1.2)), size(TWINKLE, 0.15, 0.3), colour(soft((0.55, 0.6, 1.5), 0.3), 1.0, 2.5, (0, 0.2, 1.2)),
                  board('pin-dot')),
        ], loop=True),
        E(h, 'snowfall-field', 'Snowfall: the storm', 400, [
            held('shade', 'Cold shadow', (0.01, 0.03, 0.08), 26.0, y=0.15, t=2.0, tex='soft-disc', blend='alpha', alpha=0.45,
                 follow=None, shift=(0, 0, 0)),
            held('rim', 'Storm edge', FROST_WHITE, 23.0, y=0.4, t=1.6, tex='ring-wispy', alpha=0.8, bright=0.5, spin_speed=14,
                 follow=None),
            held('rime', 'Rime floor', FROST, 21.0, y=0.3, t=2.0, tex='bloom-sigil', alpha=0.5, bright=0.25, spin_speed=-6,
                 follow=None),
            layer('snow', 'Driving snow', stream(150), life(0.8, 1.1), at(9.0, 'disc', radius=11.5),
                  launch('axis', (9, 13), axis=(0.15, -1, 0.1)), size(FLAT, 0.22, 0.42, stretch=0.05),
                  colour(hold(FROST_WHITE, 0.9, 0.1, 0.8), 0.6, 1.6, (0, 0.1, 0.8)), board('pin-dot', facing='velocity')),
            layer('flakes', 'Flakes', stream(60), life(1.5, 2.5), at(5.0, 'disc', radius=11.0),
                  launch('axis', (1, 3), axis=(0, -1, 0)), turbulence(3.0, 3.0, 1.0), size(TWINKLE, 0.25, 0.55),
                  colour(soft(FROST_WHITE, 0.2), 1.0, 2.5, (0, 0.15, 1.2)), spin(), board('star-glint')),
            layer('gale', 'Gale', stream(10), life(1.6, 2.2), at(1.0, 'ring', radius=9.0, inner=0.6),
                  orbit(40, 70), launch('up', (0.2, 0.8)), size([(0, 0.5), (1, 1.2)], 4.0, 7.0), spin(0, 360, -20, 20),
                  ('flipbook', {'first': 14, 'last': 63}), colour(matter((0.75, 0.85, 1.0), 0.3)),
                  board('fire-smoke', blend='alpha', soft=1.5)),
            layer('vortex', 'Wing vortex', stream(36), life(1.0, 1.4),
                  ('shape', {'shape': 'cylinder', 'radius': 1.6, 'height': 3.5, 'offset': [0, 0.5, 0]}),
                  orbit(200, 320), launch('up', (1, 3)), size(TWINKLE, 0.25, 0.45),
                  colour(soft(FROST_WHITE, 0.2), 1.0, 3.0, (0, 0.2, 1.6)), spin(), board('star-glint')),
            held('aura', 'Cold light', FROST, 7.0, y=3.0, t=1.0, tex='soft-dot-wide', facing='camera', alpha=0.6, bright=0.5,
                 follow=None, shift=(0, 0.2, 0.4)),
        ], [dict(light('light', '#a8dcff', 18.0, 4.0, 10.0, 400), sustain=True),
            sound('gust', 'asset.audio.spells.frost-impact', 0.6, 0.7)]),
        E(h, 'snowfall-blast', 'Snowfall: ice blast', 40, [
            layer('comet', 'Falling ice', burst(1), life(0.25), path('target', 'target', (1.5, 12, 0.8), (0, 0.4, 0)),
                  ('emit', {'when': 'distance', 'interval': 0.35, 'count': [1, 1], 'chance': 1.0}, 'trail'),
                  ('emit', {'when': 'death', 'count': [1, 1], 'chance': 1.0}, 'land'),
                  size(FLAT, 1.8), colour(hold(FROST_WHITE, 1.0, 0.1, 1.0), 1.5, 1.5, (0, 0.1, 1.5)), board('star-glint')),
            layer('trail', 'Ice trail', on('comet', 'trail'), life(0.3, 0.4), size([(0, 1.0), (1, 0.2)], 0.8),
                  colour(soft(FROST_WHITE, 0.1), 1.0, 1.0, (0, 0.2, 1.0)), board('soft-dot-tight')),
            layer('burst', 'Ice burst', on('comet', 'land', spray=0.06, rate=320), life(0.3, 0.6),
                  launch('random', (5, 11)), physics(-8, 2.5), size([(0, 0.4), (0.08, 1.0), (1, 0.0)], 0.35, 0.7, stretch=0.05),
                  colour(hot(FROST_WHITE, 0.08), 1.0, 4.0, (0, 0.2, 3.0)), board('pin-dot', facing='velocity')),
            layer('ring', 'Blast ring', on('comet', 'land'), life(0.4), size([(0, 0.2), (0.4, 0.9), (1, 1.0)], 5.0),
                  colour(hot(FROST_WHITE, 0.08), 1.0, 1.0, (0, 0.2, 2.5)), spin(), ground('ring-clean', 0.4)),
            layer('flash', 'Blast flash', on('comet', 'land'), life(0.22), size(POP, 4.5),
                  colour(hot(FROST_WHITE, 0.1), 1.0, 1.0, (0, 0.1, 2.0)), spin(), board('burst-flash')),
            layer('mist', 'Mist', on('comet', 'land', spray=0.05, rate=80), life(0.8, 1.2), launch('random', (1, 3)),
                  physics(0.4, 1.5), size([(0, 0.5), (1, 1.2)], 1.6, 2.6), ('flipbook', {'first': 14, 'last': 63}),
                  colour(matter((0.75, 0.85, 1.0), 0.3)), board('fire-smoke', blend='alpha', soft=0.8)),
        ]),
    ]
    text = {
        f'unit.lanes.{h}.name': 'Rime Moth',
        f'unit.lanes.{h}.description': 'Support. Freezes, roots and buries foes in snow.',
        ability_id(h, 'hoarfrost') + '.name': 'Hoarfrost',
        ability_id(h, 'hoarfrost') + '.description': 'Frost bursts at a point: 130/170/210/260 damage, and enemies move and attack 20/30/40/50% slower for 4.5 seconds.',
        ability_id(h, 'frost-snare') + '.name': 'Frost Snare',
        ability_id(h, 'frost-snare') + '.description': 'Ice holds an enemy in place, unable to attack, and bites 100/150/200/250 over 1.5/2/2.5/3 seconds. Holds creeps for 10.',
        ability_id(h, 'dewfall') + '.name': 'Dewfall',
        ability_id(h, 'dewfall') + '.description': 'Aura. Allied heroes everywhere regain 1/1/2/2 more mana a second.',
        ability_id(h, 'snowfall') + '.name': 'Snowfall',
        ability_id(h, 'snowfall') + '.description': 'Channel. Ice blasts fall around the Rime Moth for 10 seconds, 23/37/55 each; enemies near are slowed.',
    }
    effects += weapon_fx(h, {'path': ('#f2fbff', '#ffffff'), 'tail': ('#9fdcff', '#3f86d8'), 'glow': ('#bfe8ff', '#4f8fe0'),
                             'drops': ('#dff4ff', '#6fa8e8'), 'sparkles': ('#ffffff', '#cdeeff')},
                         {'flare': ('#f2fbff', '#ffffff'), 'ring': ('#9fdcff', '#ffffff'), 'drops': ('#cdeeff', '#5f9ae0')})
    k = kit('unit.ants.royal-alchemist', [17, 1], ranged(cells(600), cells(900), 18), 7.5, 4.6,
            attrs('int', (18, 2.2), (16, 1.6), (16, 3.3)), h, ['hoarfrost', 'frost-snare', 'dewfall', 'snowfall'],
            {'hoarfrost': ai(20), 'frost-snare': ai(20), 'dewfall': ai(40), 'snowfall': ai(20, threat=8)},
            weapon_presentation(h))
    return abilities, effects, text, k, {}


# =======================================================================================
# Rendhorn (plays like Axe): Bellow, Bloodthirst, Horn Whirl, Execution.
# =======================================================================================
def rendhorn():
    h = 'rendhorn'
    e = lambda n: effect_id(h, n)  # noqa: E731
    call = cells(300)
    abilities = {
        'bellow': {
            'activation': 'targeted',
            'ranks': ranks_of({'taunt': [72, 88, 104, 120], 'armor': [12, 13, 14, 15], 'mana': [80, 90, 100, 110],
                               'cooldown': [ticks(17), ticks(15), ticks(13), ticks(11)]}),
            'targeting': targeting('self', ['ally']),
            'cast': cast(16, 20, rp('mana'), rp('cooldown')),
            'onRelease': [status('taunted', rp('taunt'), query=query(call, maxTargets=32), taunt=True, dispel=False),
                          status('battle-hide', rp('taunt'), target='caster', polarity='positive', dispel=False,
                                 rankedModifiers={'armor': rp('armor')})],
            'presentation': {'animations': anims('bellow', recover='idle'), 'effects': [
                bind('roar', e('bellow-roar'), 'released', 'caster'),
                bind('taunted', e('taunted'), 'statusApplied', status='taunted', lasting=True),
                bind('hide', e('battle-hide'), 'statusApplied', status='battle-hide', lasting=True)]}},
        'bloodthirst': {
            'activation': 'targeted',
            'ranks': ranks_of({'bite': [8, 12, 16, 20], 'mana': [50, 60, 70, 80],
                               'cooldown': [ticks(20), ticks(16), ticks(12), ticks(8)]}),
            'targeting': targeting('unit', ['enemy'], cells(750)),
            'cast': cast(12, 16, rp('mana'), rp('cooldown')),
            'onRelease': [status('hunger', ticks(12), modifiers={'moveSpeedPermille': -120},
                                 periodic={'intervalTicks': 20, 'damage': rp('bite'), 'damageType': 'spell'})],
            'triggers': [{'id': 'sated', 'event': 'kill', 'whileStatus': 'hunger', 'operations': [
                {'op': 'removeStatus', 'target': 'caster', 'amount': 1, 'statuses': ['hunger']}]}],
            'presentation': {'animations': anims('cast', recover='idle'), 'effects': [
                bind('bolt', e('bloodthirst-bolt'), 'released', 'target'),
                bind('mark', e('bloodthirst-mark'), 'statusApplied', status='hunger'),
                bind('hunger', e('hunger'), 'statusApplied', status='hunger', lasting=True)]}},
        'horn-whirl': dict(passive_shell(), **{
            'ranks': ranks_of({'damage': [70, 100, 130, 160]}),
            'triggers': [{'id': 'whirl', 'event': 'weaponDamaged', 'chancePermille': 170, 'cooldownTicks': 12,
                          'operations': [status('whirling', 12, target='caster', polarity='positive', dispel=False),
                                         damage(rp('damage'), query=query(cells(275), maxTargets=32))]}],
            'presentation': {'animations': anims('idle'), 'effects': [
                bind('spin', e('horn-whirl-spin'), 'statusApplied', status='whirling'),
                bind('cut', e('horn-whirl-cut'), 'damaged', 'target')]}}),
        'execution': {
            'activation': 'targeted',
            'piercesSpellImmunity': True,
            'ranks': ranks_of({'threshold': [250, 350, 450], 'damage': [150, 250, 300], 'mana': [60, 120, 180],
                               'cooldown': [ticks(75), ticks(65), ticks(55)]}),
            'targeting': targeting('unit', ['enemy'], 4),  # 3 can't be reached through a crowded melee
            'cast': cast(16, 24, rp('mana'), rp('cooldown')),
            'onRelease': [
                {'op': 'branch',
                 'condition': {'kind': 'resource', 'of': 'target', 'resource': 'health', 'measure': 'current',
                               'comparison': 'lte', 'value': rp('threshold')},
                 'then': [damage(100000, record='culled')],
                 'else': [damage(rp('damage'), record='hurt')]},
                {'op': 'branch',
                 'condition': {'kind': 'result', 'id': 'culled', 'stat': 'kills', 'comparison': 'gte', 'value': 1},
                 'then': [{'op': 'cooldown', 'target': 'caster', 'amount': 144000, 'scope': 'ability'},
                          status('bloodrush', ticks(6), query=query(cells(900), ['ally'], allowSelf=True, maxTargets=32),
                                 polarity='positive', modifiers={'moveSpeedPermille': 300})],
                 'else': [{'op': 'cooldown', 'target': 'caster', 'amount': 0, 'scope': 'ability'}]}],
            'presentation': {'animations': anims('execute', recover='idle', fallback='attack'), 'push': 9, 'effects': [
                bind('wind', e('execution-wind'), 'accepted', 'caster'),
                bind('doom', e('execution-doom'), 'accepted', 'target'),
                bind('chop', e('execution-chop'), 'damaged', 'target'),
                bind('rush', e('bloodrush'), 'statusApplied', status='bloodrush')]}},
    }
    effects = [
        E(h, 'bellow-roar', 'Bellow: roar', 60, [
            shade('shade', 10.0, t=1.0, alpha=0.35, c=(0.08, 0.01, 0.01)),
            flash('flash', (1.8, 0.35, 0.25), 8.0, y=3.0, t=0.3),
            shock('ring', (1.8, 0.6, 0.5), 9.5, t=0.4),
            shock('ring2', CRIMSON, 10.5, t=0.55, tex='ring-thick', time=0.08),
            smear('smear', CRIMSON, 9.0, rate=24, dur=0.3),
            layer('dust', 'Dust thrown out', burst(14), life(0.6, 1.0), at(0.4, 'ring', radius=1.2),
                  launch('outward', (10, 16)), physics(1.0, 2.6), size([(0, 0.5), (1, 1.4)], 1.8, 3.0),
                  spin(0, 360, -40, 40), ('flipbook', {'first': 14, 'last': 63}), colour(matter(DUST, 0.45)),
                  board('fire-smoke', blend='alpha', soft=0.8)),
            layer('streaks', 'War cry', burst(34), life(0.3, 0.5), at(1.8, 'ring', radius=1.0),
                  launch('outward', (18, 28)), physics(0, 3.0), size([(0, 0.4), (0.1, 1.0), (1, 0.2)], 0.5, 1.0, stretch=0.08),
                  colour(hot(CRIMSON, 0.08), 1.0, 3.0, (0, 0.2, 2.5)), board('soft-beam-thin', facing='velocity')),
        ], [light('light', '#ff5a40', 11.0, 2.5, 14.0, 14), sound('roar', 'asset.audio.combat.blunt-2', 1.0, 0.55)]),
        E(h, 'taunted', 'Bellow: taunted', 30, [
            layer('mark', 'Rage mark', stream(5), life(0.3, 0.4), at(OVERHEAD, follow='emitter'),
                  size([(0, 0.5), (0.2, 1.0), (1, 0.6)], 1.4, 1.7), colour(hot(CRIMSON, 0.2), 1.0, 1.4, (0, 0.2, 2.0)),
                  spin(), board('star-glint')),
            layer('ring', 'Rage ring', stream(1.5), life(0.7), at(0.3, follow='emitter'), size([(0, 1.0), (1, 0.6)], 3.0),
                  colour(late(CRIMSON), 0.7, 0.7, (0, 0.2, 1.2)), spin(), ground('ring-wispy', 0.4)),
        ], loop=True),
        E(h, 'battle-hide', 'Bellow: battle hide', 40, [
            held('shell', 'Hide shell', STEEL, 7.0, y=CHEST, t=0.9, tex=VFX + 'shell', facing='camera', alpha=0.6, bright=0.6,
                 shift=(0, 0.1, 0.6)),
            layer('glints', 'Hide glints', stream(14), life(0.4, 0.7), at(CHEST, 'sphere', radius=2.4, inner=0.9, follow='emitter'),
                  size(TWINKLE, 0.3, 0.6), colour(soft(STEEL, 0.2), 1.0, 3.0, (0, 0.1, 1.5)), spin(), board('star-glint')),
        ], loop=True),
        E(h, 'bloodthirst-bolt', 'Bloodthirst: the hunger leaps', 20, [
            layer('bolt', 'Blood bolt', burst(1), life(0.16), path('caster', 'target', (0, 2.6, 0), (0, 1.8, 0), arc=0.25),
                  ('emit', {'when': 'distance', 'interval': 0.25, 'count': [1, 1], 'chance': 1.0}, 'streak'),
                  size(FLAT, 1.6), colour(hold((2.0, 0.5, 0.4), 1.0, 0.05, 1.0), 1.5, 1.5, (0, 0.2, 1.5)), board('soft-dot-wide')),
            layer('streak', 'Streak', on('bolt', 'streak'), life(0.2, 0.3), size([(0, 1.0), (1, 0.2)], 1.1, 1.4),
                  colour(hot(CRIMSON, 0.05), 1.2, 1.8, (0, 0.25, 1.8)), board('soft-dot-wide')),
        ]),
        E(h, 'bloodthirst-mark', 'Bloodthirst: marked', 60, [
            flash('flash', (1.9, 0.3, 0.25), 6.0, y=CHEST, t=0.28, time=0.14),
            shock('ring', CRIMSON, 6.0, t=0.4, tex='ring-thick', time=0.14),
            decal('sigil', CRIMSON, 4.6, t=1.3, tex='bloom-sigil', spin_speed=90, time=0.14, shift=(0, 0.25, 1.8)),
            column('rise', CRIMSON, 60, 0.3, r=0.8, speed=(10, 16), t=(0.3, 0.45), w=(0.6, 1.0), stretch=0.12, rise=6,
                   time=0.14, bright=(0.8, 1.8), shift=(0, 0.25, 2.2)),
            sparks('drops', (1.7, 0.18, 0.12), 20, (5, 9), (0.4, 0.7), y=CHEST, g=-20, drag=1.0, w=(0.3, 0.5), time=0.14,
                   bright=(1.0, 3.0), shift=(0, 0.25, 1.6)),
            splash('blood', 14, y=CHEST, speed=(4, 8), time=0.14),
        ], [sound('sting', 'asset.audio.combat.acid-2', 0.6, 0.8, 5)]),
        E(h, 'hunger', 'Bloodthirst: hunger', 40, [
            held('body', 'Hunger stain', (0.4, 0.01, 0.03), 3.8, y=0.25, t=1.0, tex=VFX + 'blast-ring', alpha=0.9, blend='alpha',
                 shift=(0, 0, 0)),
            held('ring', 'Hunger ring', CRIMSON, 3.4, y=0.3, t=1.0, tex='ring-clean', alpha=0.9, bright=1.0, spin_speed=40,
                 shift=(0, 0.3, 1.8)),
            layer('beat', 'Heartbeat', stream(2), life(0.45), at(0.35, follow='emitter'), size([(0, 0.35), (1, 1.0)], 4.6),
                  colour(hot(CRIMSON, 0.1), 1.0, 1.0, (0, 0.25, 2.0)), spin(), ground('ring-clean', 0.4)),
            layer('mark', 'Hunger mark', stream(4), life(0.45, 0.55), at(OVERHEAD, follow='emitter'),
                  size([(0, 0.6), (0.2, 1.0), (1, 0.7)], 1.5, 1.8), colour(hot(CRIMSON, 0.2), 1.2, 1.6, (0, 0.25, 2.2)),
                  spin(0, 360, 60), board('cross-glint')),
            layer('drip', 'Blood drip', stream(12), life(0.5, 0.8), at(CHEST, 'sphere', radius=0.7, follow='emitter'),
                  launch('random', (0.2, 1.0)), physics(-14), size(FLAT, 0.24, 0.36, stretch=0.04),
                  colour(hot((1.7, 0.16, 0.1), 0.1), 1.0, 2.0, (0, 0.25, 1.4)), board('pin-dot', facing='velocity')),
            layer('motes', 'Motes', stream(10), life(0.6, 1.0), at(1.0, 'disc', radius=1.0, follow='emitter'),
                  launch('up', (1, 2.5)), size(TWINKLE, 0.25, 0.4), colour(soft(CRIMSON, 0.2), 1.0, 3.0, (0, 0.25, 1.6)), board('pin-dot')),
        ], loop=True),
        E(h, 'horn-whirl-spin', 'Horn Whirl: spin', 30, [
            layer('sweep', 'Sweep', burst(2), life(0.3, 0.38), at(1.0), size([(0, 0.5), (0.4, 1.0), (1, 1.05)], 8.2),
                  colour(hot((1.6, 0.9, 0.8), 0.1), 1.0, 1.0, (0, 0.2, 2.0)), spin(0, 360, 900), ground('ring-wispy', 0.5)),
            layer('arc', 'Axe arc', burst(44), life(0.25, 0.4), at(1.6, 'ring', radius=2.6, inner=0.7),
                  orbit(700, 900), launch('up', (0.2, 0.8)), size([(0, 0.4), (0.2, 1.0), (1, 0.3)], 0.6, 1.1, stretch=0.05),
                  colour(hot((1.6, 1.2, 1.1), 0.1), 1.0, 2.5, (0, 0.2, 2.0)), board('soft-beam-thin', facing='velocity')),
            layer('dust', 'Dust', burst(8), life(0.5, 0.8), at(0.4, 'ring', radius=1.5), launch('outward', (5, 9)),
                  physics(0.5, 2.5), size([(0, 0.5), (1, 1.2)], 1.4, 2.2), ('flipbook', {'first': 14, 'last': 63}),
                  colour(matter(DUST, 0.4)), board('fire-smoke', blend='alpha', soft=0.6)),
        ], [sound('swish', 'asset.audio.combat.blade-3', 0.7, 0.75)]),
        E(h, 'horn-whirl-cut', 'Horn Whirl: cut', 20, [
            sparks('sparks', (1.6, 0.4, 0.3), 10, (6, 10), (0.2, 0.4), y=1.6),
            flash('flash', CRIMSON, 2.4, y=1.6, t=0.18, tex='soft-dot-wide', shift=(0, 0.2, 1.0)),
        ]),
        E(h, 'execution-wind', 'Execution: wind-up', 24, [
            layer('gather', 'Gathering', burst(36), life(0.36, 0.4), at(3.4, 'sphere', radius=3.5, inner=0.6),
                  launch('outward', (-10, -8)), size([(0, 0.4), (0.6, 1.0), (1, 0.4)], 0.4, 0.8, stretch=0.04),
                  colour(late(CRIMSON), 1.0, 4.0, (0, 0.25, 2.5)), board('pin-dot', facing='velocity')),
            layer('glow', 'Axe glow', burst(1), life(0.4), at(3.6), size([(0, 0.2), (0.9, 1.0), (1, 0.6)], 4.0),
                  colour(late(CRIMSON), 1.3, 1.3, (0, 0.25, 2.0)), board('soft-dot-wide')),
        ]),
        E(h, 'execution-doom', 'Execution: doomed', 24, [
            layer('reticle', 'Doom ring', burst(1), life(0.42), at(0.35), size([(0, 1.0), (0.85, 0.3), (1, 0.25)], 9.0),
                  colour(late((1.8, 0.25, 0.2)), 1.3, 1.3, (0, 0.25, 2.5)), spin(0, 360, 120), ground('ring-thick', 0.5)),
            layer('sigil', 'Doom sigil', burst(1), life(0.42), at(0.3), size([(0, 1.3), (1, 0.9)], 6.0),
                  colour(late(CRIMSON), 1.0, 1.0, (0, 0.25, 1.6)), spin(0, 360, -90), ground('bloom-sigil', 0.4)),
            layer('mark', 'Overhead blade', burst(1), life(0.42), at(OVERHEAD + 1.0), size([(0, 0.3), (0.9, 1.0), (1, 1.2)], 2.6),
                  colour(late((2.0, 0.5, 0.4)), 1.3, 1.3, (0, 0.25, 2.5)), spin(45, 45), board('cross-glint')),
        ]),
        E(h, 'execution-chop', 'Execution: the chop', 120, [
            shade('shade', 13.0, t=1.8, alpha=0.55, c=(0.08, 0.0, 0.01)),
            layer('blade', 'Falling blade', burst(1), life(0.14), path('target', 'target', (0, 12, 0), (0, 0.5, 0),
                                                                   progress=[(0, 0.0), (1, 1.0)]),
                  ('emit', {'when': 'death', 'count': [1, 1], 'chance': 1.0}, 'chop'),
                  size(FLAT, 3.6, stretch=0.08), colour(hold((2.4, 2.1, 2.0), 1.0, 0.05, 1.0), 1.8), board('soft-beam', facing='velocity')),
            layer('edge', 'Blade glow', burst(1), life(0.14), path('target', 'target', (0, 12, 0), (0, 0.5, 0),
                                                                  progress=[(0, 0.0), (1, 1.0)]),
                  size(FLAT, 5.0, stretch=0.1), colour(hold((1.8, 0.3, 0.25), 1.0, 0.05, 1.0), 1.0, 1.0, (0, 0.25, 1.5)),
                  board('soft-beam', facing='velocity')),
            layer('flash', 'Flash', on('blade', 'chop'), life(0.35), size(POP, 14.0),
                  colour(hot((2.2, 0.7, 0.5), 0.1), 1.0, 1.0, (0, 0.15, 3.0)), spin(), board('burst-flash')),
            layer('core', 'White core', on('blade', 'chop'), life(0.22), size(POP, 6.0),
                  colour(hot((2.6, 2.4, 2.3), 0.08), 1.0, 1.0, (0, 0.05, 3.0)), board('soft-dot-wide')),
            layer('shock', 'Shock', on('blade', 'chop'), life(0.5), size([(0, 0.15), (0.4, 0.85), (1, 1.0)], 15.0),
                  colour(hot((1.9, 0.45, 0.35), 0.08), 1.0, 1.0, (0, 0.25, 3.0)), spin(), ground('ring-clean', 0.5)),
            layer('wave', 'Blood wave', on('blade', 'chop'), life(0.7), size([(0, 0.1), (0.5, 0.85), (1, 1.0)], 11.0),
                  colour(hot(CRIMSON, 0.1), 1.2, 1.2, (0, 0.25, 2.0)), spin(), ground('ring-thick', 0.5)),
            layer('cleave', 'Cleave', on('blade', 'chop'), life(0.4), size([(0, 0.2), (0.08, 1.0), (1, 1.15)], 16.0),
                  colour(hot((2.6, 1.8, 1.7), 0.08), 1.0, 1.0, (0, 0.1, 3.0)), spin(-6, 6), board('soft-beam')),
            layer('cuts', 'Cuts', on('blade', 'chop'), life(0.35, 0.45), size([(0, 0.4), (0.12, 1.0), (1, 1.12)], 9.0, 11.0),
                  colour([(0, [0, 0, 0, 0]), (0.06, [2.6, 2.4, 2.4, 1]), (0.3, list(CRIMSON) + [0.9]), (1, [0.4, 0.0, 0.0, 0])], 1.0, 1.5, (0, 0.2, 2.5)),
                  spin(0, 360), board(SLASH, blend='alpha')),
            layer('crack', 'Blood sigil', on('blade', 'chop'), life(2.2), size([(0, 0.3), (0.06, 1.0), (1, 1.05)], 9.0),
                  colour([(0, [0, 0, 0, 0]), (0.04, [1.6, 0.15, 0.12, 1]), (0.4, [0.9, 0.06, 0.05, 0.8]), (1, [0, 0, 0, 0])], 1.0, 1.0, (0, 0.25, 1.6)),
                  spin(), ground('bloom-sigil', 0.4)),
            layer('geyser', 'Blood geyser', on('blade', 'chop', spray=0.25, rate=500), life(0.7, 1.1),
                  launch('cone', (11, 21), 26), physics(-30, 0.3), size([(0, 0.6), (0.15, 1.0), (1, 0.5)], 0.6, 1.1, stretch=0.04),
                  colour(matter(BLOOD, 0.95, 0.05, (0.15, 0.0, 0.01))), board('soft-dot-tight', blend='alpha', facing='velocity')),
            layer('drops', 'Glowing drops', on('blade', 'chop', spray=0.2, rate=260), life(0.5, 0.9),
                  launch('cone', (10, 18), 35), physics(-26, 0.4), size([(0, 0.5), (0.1, 1.0), (1, 0.4)], 0.35, 0.6, stretch=0.05),
                  colour(hot((1.8, 0.2, 0.15), 0.08), 1.0, 3.0, (0, 0.25, 2.0)), board('pin-dot', facing='velocity')),
            layer('splat', 'Splat', on('blade', 'chop'), life(3.0), size([(0, 0.3), (0.05, 1.0), (1, 1.05)], 7.0),
                  colour([(0, [0.32, 0.02, 0.03, 0]), (0.04, [0.32, 0.02, 0.03, 0.8]), (0.75, [0.32, 0.02, 0.03, 0.65]), (1, [0.32, 0.02, 0.03, 0])]),
                  spin(), board('ground-scorch', blend='alpha', facing='ground', soft=0.15)),
            layer('sparks', 'Sparks', on('blade', 'chop', spray=0.05, rate=900), life(0.3, 0.8),
                  launch('random', (12, 22)), physics(-12, 2.0), size([(0, 0.4), (0.07, 1.0), (1, 0.0)], 0.45, 0.9, stretch=0.06),
                  colour(hot((1.9, 0.8, 0.6), 0.08), 1.0, 4.0, (0, 0.2, 3.0)), board('pin-dot', facing='velocity')),
            debris('chunks', 12, c=(0.3, 0.06, 0.05), y=1.2, time=0.14),
            column('pillar', CRIMSON, 140, 0.45, r=1.2, speed=(35, 55), t=(0.3, 0.55), w=(1.2, 2.4), stretch=0.14, time=0.14,
                   bright=(0.8, 2.0), shift=(0, 0.25, 2.6)),
            pool('glow', (1.6, 0.15, 0.1), 14.0, t=1.2, time=0.14, bright=(0.45, 0.6)),
            motes('embers', CRIMSON, 60, 0.6, t=(0.9, 1.6), y=1.4, r=3.0, rise=3.0, time=0.15, speed=(3, 8)),
        ], [light('light', '#ff3020', 16.0, 2.5, 30.0, 20, 6), sound('chop', 'asset.audio.combat.blade-1', 1.0, 0.7, 5),
            sound('thud', 'asset.audio.combat.blunt-1', 0.9, 0.6, 6)]),
        E(h, 'bloodrush', 'Execution: blood rush', 40, [
            layer('streaks', 'Rush', stream(40, 0.5), life(0.3, 0.5), at(0.4, 'disc', radius=1.2),
                  launch('up', (6, 10)), size([(0, 0.4), (0.2, 1.0), (1, 0.3)], 0.5, 0.9, stretch=0.12),
                  colour(hot(CRIMSON, 0.1), 1.0, 2.5, (0, 0.2, 2.0)), board('soft-beam-thin', facing='velocity')),
            shock('ring', CRIMSON, 4.0, t=0.4, tex='ring-thick'),
        ]),
    ]
    text = {
        f'unit.lanes.{h}.name': 'Rendhorn',
        f'unit.lanes.{h}.description': 'Initiator. Taunts, spins and cuts the weak down.',
        ability_id(h, 'bellow') + '.name': 'Bellow',
        ability_id(h, 'bellow') + '.description': 'Nearby enemies must attack the Rendhorn for 1.8/2.2/2.6/3 seconds. Gains 12/13/14/15 armour meanwhile.',
        ability_id(h, 'bloodthirst') + '.name': 'Bloodthirst',
        ability_id(h, 'bloodthirst') + '.description': 'An enemy bleeds 16/24/32/40 a second and is slowed for 12 seconds, or until it kills.',
        ability_id(h, 'horn-whirl') + '.name': 'Horn Whirl',
        ability_id(h, 'horn-whirl') + '.description': 'When struck, may spin and deal 70/100/130/160 damage to all around.',
        ability_id(h, 'execution') + '.name': 'Execution',
        ability_id(h, 'execution') + '.description': 'Kills an enemy with 250/350/450 health or less outright, else deals 150/250/300. A kill resets it and speeds up allies.',
    }
    k = kit('unit.ants.marshal', [29, 0], dict(MELEE, attack={'windupTicks': 16, 'recoveryTicks': 14, 'rangeBuffer': 0.3}),
            8.3, 4.8, attrs('str', (25, 2.8), (20, 1.7), (18, 1.6)), h,
            ['bellow', 'bloodthirst', 'horn-whirl', 'execution'],
            {'bellow': ai(20, threat=3), 'bloodthirst': ai(20), 'horn-whirl': ai(40), 'execution': ai(10)})
    return abilities, effects, text, k, {}


# =======================================================================================
# Scythe Dancer (plays like Juggernaut): Whirling Scythes, Sap Totem, Keen Edge,
# Hundred Cuts.
# =======================================================================================
TOTEM = 'unit.lanes.scythe-dancer-totem'


def scythe_dancer():
    h = 'scythe-dancer'
    e = lambda n: effect_id(h, n)  # noqa: E731
    fury = cells(250)
    abilities = {
        'whirling-scythes': {
            'activation': 'targeted',
            'persistent': {'durationTicks': ticks(5), 'intervalTicks': 8, 'anchor': 'caster', 'endsWithCaster': True},
            'ranks': ranks_of({'cut': [17, 22, 27, 32], 'mana': [120, 110, 100, 90],
                               'cooldown': [ticks(42), ticks(34), ticks(26), ticks(18)]}),
            'targeting': targeting('self', ['ally']),
            'cast': cast(0, 6, rp('mana'), rp('cooldown')),
            'onRelease': [status('whirl', 16, target='caster', polarity='positive', dispel=False, lifetime='instance',
                                 spellImmunity='hostile', disarm=True),
                          damage(rp('cut'), query=query(fury, maxTargets=32))],
            'presentation': {'animations': anims('whirl', fallback='attack'), 'effects': [
                bind('storm', e('scythe-storm'), 'statusApplied', status='whirl', lasting=True),
                bind('cut', e('scythe-cut'), 'damaged', 'target')]}},
        'sap-totem': {
            'activation': 'targeted',
            'ranks': ranks_of({'mana': [120, 125, 130, 135], 'cooldown': [ticks(60)] * 4}),
            'targeting': targeting('point', ['ally'], cells(350), radius=1, allow_self=True),
            'cast': cast(12, 16, rp('mana'), rp('cooldown')),
            'onRelease': [{'op': 'summon', 'target': 'point', 'amount': 1,
                           'definition': {'byRank': [f'{TOTEM}-{n}' for n in range(1, 5)]},
                           'durationTicks': ticks(25), 'replace': True, 'radius': 3, 'maxActive': 1}],
            'presentation': {'animations': anims('cast', recover='idle'), 'effects': [
                bind('plant', e('totem-plant'), 'summoned', 'target')]}},
        'keen-edge': dict(passive_shell(), **{
            'ranks': ranks_of({'chance': [200, 250, 300, 350]}),
            'combatModifiers': {'critical': {'chancePermille': rp('chance'), 'multiplierPermille': 1800}},
            'presentation': {'animations': anims('idle'), 'effects': [
                bind('crit', e('keen-crit'), 'criticalStrike', 'target')]}}),
        'hundred-cuts': {
            'activation': 'targeted',
            'delivery': {'kind': 'chain', 'bounces': rp('cuts'), 'radius': cells(425), 'intervalTicks': 14,
                         'retentionPermille': 1000, 'repeatTargets': True},
            'ranks': ranks_of({'cuts': [6, 9, 12], 'bonus': [20, 40, 60], 'mana': [200, 275, 350],
                               'cooldown': [ticks(140), ticks(120), ticks(100)]}),
            'targeting': targeting('unit', ['enemy'], cells(350)),
            'cast': cast(12, 8, rp('mana'), rp('cooldown')),
            'onRelease': [
                {'op': 'teleport', 'target': 'caster', 'amount': 5, 'destination': 'target', 'preserveOffset': False},
                status('untouchable', 20, target='caster', polarity='positive', dispel=False, modifiers={'invulnerable': True}),
                damage(rp('bonus'), kind='hero', scale={'source': 'caster', 'stat': 'attackDamage', 'permille': 1000})],
            'presentation': {'animations': anims('dash', recover='idle', fallback='attack'), 'push': 6, 'effects': [
                bind('start', e('cuts-start'), 'released', 'caster'),
                bind('slash', e('cuts-slash'), 'impact', 'target'),
                bind('blink', e('cuts-blink'), 'teleported', 'target'),
                bind('trail', e('cuts-trail'), 'statusApplied', status='untouchable', lasting=True)]}},
    }
    # The Sap Totem's ward: a moving wisp of sap healing allies near it, one per rank.
    mend = {
        'id': ability_id(h, 'sap-totem-mend'),
        'activation': 'passive', 'targeting': targeting('self', ['ally']), 'cast': cast(), 'onRelease': [],
        'ranks': ranks_of({'mend': [20, 30, 40, 50]}),
        'innate': [status('sap', 0, target='caster', polarity='positive', dispel=False, lifetime='untilDeath')],
        'triggers': [{'id': 'mend', 'event': 'interval', 'intervalTicks': 40, 'operations': [
            {'op': 'heal', 'target': 'target', 'query': query(cells(500), ['ally'], maxTargets=32), 'amount': 0,
             'scale': {'source': 'recipient', 'stat': 'maxHealth', 'permille': rp('mend')}}]}],
        'presentation': {'animations': anims('idle'), 'effects': [
            bind('aura', e('totem-aura'), 'statusApplied', status='sap', lasting=True),
            bind('mend', e('totem-mend'), 'healed', 'target')]}}
    extra = {'abilities/heroes/scythe-dancer/sap-totem-mend.json': mend}
    for n in range(1, 5):
        binding = [{'id': 'mend', 'ability': mend['id'], 'initialRank': n, 'controls': ['player', 'ai', 'scenario']}]
        unit = {'id': f'{TOTEM}-{n}'}
        if n == 1:
            unit.update({'base': 'unit.neutral.willow-wisp', 'creation': None, 'hero': False, 'selectionClass': 'army',
                         'body': {'maxHp': 150, 'armor': 0, 'armorType': 'light'}, 'vision': 7, 'supplyCost': 0,
                         'level': 1, 'bounty': [], 'experienceYield': 0, 'modelScale': 1.6, 'behaviorSets': [],
                         'behaviors': {'combat': None, 'movement': {'speed': 11}}})
        else:
            unit['base'] = f'{TOTEM}-1'
        unit.setdefault('behaviors', {})['abilities'] = {'maxMana': 1, 'manaRegenPerSecond': 0, 'bindings': binding}
        extra[f'units/summons/scythe-dancer-totem-{n}.json'] = unit

    orchid_white = (1.6, 1.35, 1.7)
    effects = [
        E(h, 'scythe-storm', 'Whirling Scythes: the storm', 24, [
            layer('blades', 'Blades', stream(80), life(0.25, 0.4),
                  ('shape', {'shape': 'ring', 'radius': 2.6, 'inner': 0.4, 'height': 1.6, 'offset': [0, 0.6, 0], 'follow': 'emitter'}),
                  orbit(720, 1000), size([(0, 0.3), (0.2, 1.0), (1, 0.3)], 0.7, 1.2, stretch=0.06),
                  colour(hot(orchid_white, 0.15), 1.0, 2.5, (0, 0.15, 2.0)), board('soft-beam-thin', facing='velocity')),
            layer('sweep', 'Sweep', stream(8), life(0.3), at(0.5, follow='emitter'), size([(0, 0.6), (0.4, 1.0), (1, 1.05)], 7.2),
                  colour(hot((1.3, 1.1, 1.5), 0.15), 0.8, 1.0, (0, 0.15, 1.5)), spin(0, 360, 900), ground('ring-wispy', 0.5)),
            layer('core', 'Spin', stream(3), life(0.5), at(0.3, follow='emitter'), size(FLAT, 5.5),
                  colour(soft((0.9, 0.75, 1.1), 0.3), 0.5), spin(0, 360, 720), ground('swirl-blur', 0.4)),
            layer('gust', 'Gust', stream(14), life(0.5, 0.8), at(0.4, 'ring', radius=1.4), launch('outward', (6, 10)),
                  physics(0.5, 2.0), size([(0, 0.5), (1, 1.3)], 1.4, 2.2), spin(0, 360, -60, 60),
                  ('flipbook', {'first': 14, 'last': 63}), colour(matter((0.55, 0.5, 0.48), 0.35)),
                  board('fire-smoke', blend='alpha', soft=0.6)),
            layer('petals', 'Petals', stream(16), life(0.5, 0.9), at(1.6, 'sphere', radius=1.5),
                  launch('outward', (4, 8)), orbit(300, 500), physics(-2, 1.5), size(TWINKLE, 0.25, 0.5),
                  colour(soft(ORCHID, 0.2), 1.0, 3.0, (0, 0.15, 1.6)), spin(), board('star-glint')),
        ], [sound('whirr', 'asset.audio.combat.blade-4', 0.35, 1.3, 0, 24)], loop=True),
        E(h, 'scythe-cut', 'Whirling Scythes: cut', 16, [
            sparks('sparks', STEEL, 5, (5, 9), (0.15, 0.3), y=1.6, w=(0.3, 0.5)),
            flash('flash', ORCHID, 1.8, y=1.6, t=0.15, tex='soft-dot-wide', shift=(0, 0.15, 1.0)),
        ]),
        E(h, 'totem-plant', 'Sap Totem: planted', 50, [
            flash('flash', GOLD, 5.0, y=1.5, t=0.3, tex='soft-dot-wide', shift=(0, 0.15, 1.6)),
            shock('ring', GOLD, 8.0, t=0.5, tex='ring-thick'),
            column('rise', GOLD, 40, 0.5, r=0.7, speed=(10, 18), t=(0.4, 0.6), w=(0.8, 1.4), stretch=0.2, rise=8, tex='soft-beam'),
            motes('motes', GOLD, 40, 0.5, y=1.2, r=1.5, rise=2.0),
        ], [sound('chime', 'asset.audio.spells.radiant-chime', 0.6)]),
        E(h, 'totem-aura', 'Sap Totem: healing ground', 80, [
            held('edge', 'Edge', GOLD, 14.2, y=0.35, t=1.6, tex='ring-thick', alpha=0.75, bright=0.6, spin_speed=12,
                 shift=(0, 0.2, 1.0)),
            held('ward', 'Ward sigil', GOLD, 4.2, y=0.3, t=1.2, tex='bloom-sigil', alpha=0.9, bright=0.9, spin_speed=40,
                 shift=(0, 0.2, 1.4)),
            layer('pulse', 'Mending pulse', stream(1), life(1.0), at(0.4, follow='emitter'), size([(0, 0.12), (1, 1.0)], 14.0),
                  colour(hot(GOLD, 0.12), 1.0, 1.0, (0, 0.2, 1.8)), spin(), ground('ring-clean', 0.4)),
            layer('core', 'Ward light', stream(4), life(0.5, 0.7), at(2.6, follow='emitter'), size([(0, 0.7), (0.4, 1.0), (1, 0.85)], 3.4),
                  colour(soft(GOLD, 0.4), 0.8, 1.0, (0, 0.2, 1.4)), board('soft-dot-wide')),
            layer('spark', 'Ward spark', stream(6), life(0.3, 0.4), at(2.6, follow='emitter'), size(TWINKLE, 1.2, 1.6),
                  colour(soft((1.6, 1.3, 0.7), 0.3), 1.0, 1.5, (0, 0.15, 1.8)), spin(0, 360, 90), board('star-glint')),
            column('beam', GOLD, 14, 0, r=0.25, speed=(6, 10), t=(0.6, 0.9), w=(0.5, 0.8), stretch=0.22, rise=4.0,
                   y=2.6, follow='emitter', bright=(0.6, 1.2), shift=(0, 0.2, 1.4)),
            layer('sap', 'Sap motes', stream(24), life(1.2, 1.8), at(0.5, 'disc', radius=6.5, follow='emitter'),
                  launch('up', (0.8, 2.0)), size(TWINKLE, 0.25, 0.45), colour(soft(GOLD, 0.2), 1.0, 3.0, (0, 0.15, 1.6)),
                  board('pin-dot')),
        ], loop=True),
        E(h, 'totem-mend', 'Sap Totem: mend', 40, [
            layer('ring', 'Mend ring', burst(1), life(0.5), at(0.3), size([(0, 0.4), (0.3, 1.0), (1, 1.1)], 3.2),
                  colour(hot(GOLD, 0.15), 1.0, 1.0, (0, 0.2, 1.8)), spin(), ground('ring-clean', 0.4)),
            layer('glints', 'Rising glints', burst(10), life(0.6, 0.9), at(1.2, 'cylinder', radius=0.9, height=2.0),
                  launch('up', (1.5, 3.5)), physics(3), size(TWINKLE, 0.35, 0.6), colour(soft(GOLD, 0.2), 1.0, 3.0, (0, 0.15, 1.8)),
                  spin(), board('cross-glint')),
            column('rise', GOLD, 24, 0.3, r=0.7, speed=(5, 9), t=(0.4, 0.6), w=(0.4, 0.7), stretch=0.18, rise=5.0,
                   bright=(0.6, 1.2), shift=(0, 0.2, 1.4)),
        ]),
        E(h, 'keen-crit', 'Keen Edge: critical', 30, [
            layer('slash', 'Slash', burst(1), life(0.22), at(2.0), size([(0, 0.3), (0.15, 1.0), (1, 1.1)], 7.0),
                  colour(hot((2.0, 1.9, 2.0), 0.1), 1.0, 1.0, (0, 0.1, 2.5)), spin(30, 60), board('soft-beam-thin')),
            layer('cross', 'Cross slash', burst(1), life(0.22), at(2.0), size([(0, 0.3), (0.15, 1.0), (1, 1.1)], 6.0),
                  colour(hot(orchid_white, 0.1), 1.0, 1.0, (0, 0.1, 2.0)), spin(120, 150), board('soft-beam-thin')),
            flash('flash', orchid_white, 3.5, y=2.0, t=0.2),
            sparks('sparks', STEEL, 18, (8, 14), (0.2, 0.4), y=2.0),
            splash('blood', 8, y=2.0, speed=(4, 8)),
        ], [sound('crit', 'asset.audio.combat.blade-3', 0.9, 1.2)]),
        E(h, 'cuts-start', 'Hundred Cuts: start', 40, [
            flash('flash', orchid_white, 5.0, y=CHEST, t=0.25, shift=(0, 0.2, 1.6)),
            decal('sigil', ORCHID, 9.0, t=1.6, tex='bloom-sigil', spin_speed=120, shift=(0, 0.2, 1.8)),
            layer('swirl', 'Swirl', burst(1), life(0.6), at(0.35), size([(0, 0.2), (0.3, 1.0), (1, 1.2)], 9.0),
                  colour(hot(ORCHID, 0.15), 0.8, 0.8, (0, 0.25, 1.4)), spin(0, 360, 600), ground('swirl', 0.4)),
            shock('ring', orchid_white, 10.0, t=0.45, tex='ring-thick'),
            sparks('petals', ORCHID, 40, (7, 14), (0.4, 0.9), y=CHEST, g=-2, tex='star-glint', w=(0.4, 0.8), stretch=0.0),
            slashes('cuts', ORCHID, 2, 6.5, y=CHEST, spread=1.0, shift=(0, 0.3, 0.8), hot=1.4),
        ], [light('light', '#e8c0ff', 10.0, 2.0, 16.0, 12)]),
        E(h, 'cuts-slash', 'Hundred Cuts: slash', 40, [
            slashes('cuts', ORCHID, 2, 5.5, y=2.0, t=(0.25, 0.35), spread=0.8, shift=(0, 0.3, 0.6), hot=1.3),
            layer('slash', 'Slash', burst(1), life(0.3), at(2.0), size([(0, 0.3), (0.12, 1.0), (1, 1.1)], 11.0),
                  colour(hot((2.2, 2.0, 2.2), 0.1), 1.0, 1.0, (0, 0.1, 2.5)), spin(20, 70), board('soft-beam-thin')),
            layer('cross', 'Cross slash', burst(1, 0.06), life(0.3), at(2.0), size([(0, 0.3), (0.12, 1.0), (1, 1.1)], 10.0),
                  colour(hot(orchid_white, 0.1), 1.0, 1.0, (0, 0.1, 2.5)), spin(110, 160), board('soft-beam-thin')),
            flash('flash', orchid_white, 3.5, y=2.0, t=0.18, shift=(0, 0.2, 1.4)),
            shock('ring', ORCHID, 7.0, t=0.35, tex='ring-clean', shift=(0, 0.3, 1.6)),
            sparks('sparks', STEEL, 36, (12, 20), (0.2, 0.5), y=2.0),
            splash('blood', 10, y=2.0, speed=(4, 9)),
            motes('petals', ORCHID, 0, 0, n=20, t=(0.6, 1.2), y=2.0, r=1.2, rise=-1.5, speed=(3, 7), tex='star-glint', w=(0.35, 0.6)),
        ], [light('light', '#f0d0ff', 8.0, 2.0, 14.0, 8), sound('swish', 'asset.audio.combat.blade-4', 0.9, 1.1)]),
        E(h, 'cuts-blink', 'Hundred Cuts: blink', 16, [
            flash('flash', ORCHID, 3.0, y=CHEST, t=0.18, tex='soft-dot-wide', shift=(0, 0.25, 1.4)),
            shock('ring', orchid_white, 5.0, t=0.3, tex='ring-wispy'),
        ]),
        E(h, 'cuts-trail', 'Hundred Cuts: untouchable', 40, [
            layer('trail', 'After-images', stream(30), life(0.4, 0.6), at(CHEST, 'sphere', radius=0.9),
                  size([(0, 1.0), (1, 0.0)], 1.6, 2.4), colour(soft((1.4, 0.8, 1.6), 0.1), 0.6, 1.0, (0, 0.3, 1.0)), board('soft-dot-wide')),
            trail('streak', ORCHID, 0.9, rate=80, t=(0.25, 0.35), y=CHEST, bright=0.7, shift=(0, 0.3, 1.0), name='Streak'),
            layer('ring', 'Ground blur', stream(5), life(0.4), at(0.4, follow='emitter'), size([(0, 0.5), (1, 1.0)], 4.0),
                  colour(soft(ORCHID, 0.2), 0.35, 0.35, (0, 0.3, 0.8)), spin(0, 360, 600), ground('swirl-blur', 0.4)),
            layer('ghost', 'Ghost light', stream(6), life(0.3), at(CHEST, follow='emitter'), size(FLAT, 4.0),
                  colour(soft(ORCHID, 0.3), 0.35, 0.45, (0, 0.25, 0.8)), board('soft-dot-wide')),
        ], loop=True),
    ]
    text = {
        f'unit.lanes.{h}.name': 'Scythe Dancer',
        f'unit.lanes.{h}.description': 'Duelist. Spins through spells and cuts a hundred times.',
        ability_id(h, 'whirling-scythes') + '.name': 'Whirling Scythes',
        ability_id(h, 'whirling-scythes') + '.description': 'Spins for 5 seconds, immune to enemy spells, dealing 85/110/135/160 a second to all around.',
        ability_id(h, 'sap-totem') + '.name': 'Sap Totem',
        ability_id(h, 'sap-totem') + '.description': 'Plants a moving totem for 25 seconds. Allies near it heal 2/3/4/5% of their health a second.',
        ability_id(h, 'sap-totem-mend') + '.name': 'Sap Mending',
        ability_id(h, 'sap-totem-mend') + '.description': 'Allies near the totem heal a share of their health every second.',
        ability_id(h, 'keen-edge') + '.name': 'Keen Edge',
        ability_id(h, 'keen-edge') + '.description': '20/25/30/35% chance to strike for 180% damage.',
        ability_id(h, 'hundred-cuts') + '.name': 'Hundred Cuts',
        ability_id(h, 'hundred-cuts') + '.description': 'Leaps between enemies 6/9/12 times, striking each with full attack damage. Untouchable while it lasts.',
        f'{TOTEM}-1.name': 'Sap Totem', f'{TOTEM}-1.description': 'Heals allies near it.',
        f'{TOTEM}-2.name': 'Sap Totem', f'{TOTEM}-2.description': 'Heals allies near it.',
        f'{TOTEM}-3.name': 'Sap Totem', f'{TOTEM}-3.description': 'Heals allies near it.',
        f'{TOTEM}-4.name': 'Sap Totem', f'{TOTEM}-4.description': 'Heals allies near it.',
    }
    k = kit('unit.ants.marshal', [22, 0], dict(MELEE, attack={'windupTicks': 13, 'recoveryTicks': 14, 'rangeBuffer': 0.3}),
            8.1, 4.8, attrs('agi', (21, 2.2), (34, 2.8), (14, 1.4)), h,
            ['whirling-scythes', 'sap-totem', 'keen-edge', 'hundred-cuts'],
            {'whirling-scythes': ai(20, threat=3), 'sap-totem': ai(40, 'wounded-ally', threat=10),
             'keen-edge': ai(40), 'hundred-cuts': ai(20)})
    return abilities, effects, text, k, extra


# =======================================================================================
# Emberwing (plays like Lina): Flame Wave, Flare Pillar, Kindle, Sunlance.
# =======================================================================================
def emberwing():
    h = 'emberwing'
    e = lambda n: effect_id(h, n)  # noqa: E731
    wave = cells(1075)
    array = cells(250)
    abilities = {
        'flame-wave': {
            'activation': 'targeted',
            'delivery': {'kind': 'line', 'speed': cells(1200), 'length': wave, 'width': 1.7},
            'ranks': ranks_of({'damage': [85, 160, 235, 310], 'mana': [100, 115, 130, 145],
                               'cooldown': [ticks(9), ticks(8), ticks(7), ticks(6)]}),
            'targeting': targeting('point', ['enemy'], wave),
            'cast': cast(18, 30, rp('mana'), rp('cooldown')),
            'onRelease': [damage(rp('damage'))],
            'presentation': {'animations': anims('wave', recover='idle', fallback='cast'), 'push': 7, 'effects': [
                bind('cast', e('flame-wave-cast'), 'released', 'caster'),
                bind('wave', e('flame-wave'), 'projectile', 'caster', delivery=True),
                bind('burn', e('flame-wave-burn'), 'damaged', 'target')]}},
        'flare-pillar': {
            'activation': 'targeted',
            'persistent': {'durationTicks': 20, 'intervalTicks': 20, 'anchor': 'point', 'delayTicks': 20},
            'ranks': ranks_of({'damage': [80, 120, 160, 200], 'stun': [64, 76, 88, 100], 'mana': [100, 110, 120, 130],
                               'cooldown': [ticks(7)] * 4}),
            'targeting': targeting('point', ['enemy'], cells(625), radius=array),
            'cast': cast(20, 8, rp('mana'), rp('cooldown')),
            'onRelease': [damage(rp('damage')), status('flared', rp('stun'), stun=True)],
            'presentation': {'animations': anims('pillar', recover='idle', fallback='cast'), 'push': 10, 'effects': [
                bind('warn', e('flare-pillar-warn'), 'released', 'target'),
                bind('blast', e('flare-pillar-blast'), 'impact', 'target'),
                bind('stunned', 'effect.lanes.fx.stun-gold', 'statusApplied', status='flared', lasting=True)]}},
        'kindle': dict(passive_shell(), **{
            'ranks': ranks_of({'haste': [160, 220, 280, 333], 'stride': [50, 60, 70, 80]}),
            'triggers': [{'id': 'kindle', 'event': 'released', 'operations': [
                status('kindle', ticks(12), target='caster', polarity='positive', dispel=False,
                       stacking={'max': 3, 'scope': 'ability'},
                       rankedModifiers={'attackSpeedPermille': rp('haste'), 'moveSpeedPermille': rp('stride')})]}],
            'presentation': {'animations': anims('idle'), 'effects': [
                bind('flare', e('kindle-flare'), 'statusApplied', status='kindle'),
                bind('kindled', e('kindled'), 'statusApplied', status='kindle', lasting=True)]}}),
        'sunlance': {
            'activation': 'targeted',
            'persistent': {'durationTicks': 10, 'intervalTicks': 10, 'anchor': 'target', 'delayTicks': 10},
            'ranks': ranks_of({'damage': [500, 700, 900], 'mana': [150, 250, 350],
                               'cooldown': [ticks(70), ticks(60), ticks(50)]}),
            'targeting': targeting('unit', ['enemy'], cells(600)),
            'cast': cast(18, 40, rp('mana'), rp('cooldown')),
            'onRelease': [damage(rp('damage'))],
            'presentation': {'animations': anims('lance', recover='idle', fallback='cast'), 'push': 14, 'effects': [
                bind('gather', e('sunlance-gather'), 'released', 'caster'),
                bind('beam', e('sunlance-beam'), 'released', 'target'),
                bind('blast', e('sunlance-blast'), 'impact', 'target')]}},
    }
    effects = [
        E(h, 'flame-wave-cast', 'Flame Wave: cast', 30, [
            flash('flash', ORANGE, 4.5, y=2.2, t=0.25),
            sparks('sparks', (1.8, 0.8, 0.3), 16, (6, 12), (0.3, 0.6), y=2.2, g=2.0),
            shock('ring', ORANGE, 4.0, t=0.3, tex='ring-wispy'),
        ], [sound('whoosh', 'asset.audio.combat.magic-2', 0.8, 0.8)]),
        E(h, 'flame-wave', 'Flame Wave: the wave', 40, [
            layer('fire', 'Flames', stream(100), life(0.5, 0.85), at(0.4, 'disc', radius=1.8),
                  launch('cone', (2, 5), 12), physics(6, 1.5), size([(0, 0.5), (0.3, 1.0), (1, 0.6)], 3.0, 4.4),
                  colour(FIRE_IN_OUT, 0.75, 1.0, (0, 0.15, 0.8)), spin(-10, 10), LOOP, board('fire-loop', soft=1.0)),
            layer('wall', 'Fire wall', stream(20), life(0.25, 0.35), at(1.2, 'sphere', radius=1.2),
                  launch('up', (2, 5)), size([(0, 0.6), (0.3, 1.0), (1, 0.8)], 4.0, 5.4),
                  colour(FIRE_IN_OUT, 0.75, 0.95, (0, 0.15, 1.0)), spin(-15, 15), LOOP, board('fire-loop', soft=1.0)),
            layer('head', 'Hot front', stream(40), life(0.2, 0.3), at(1.4, 'sphere', radius=0.8),
                  size([(0, 0.5), (0.3, 1.0), (1, 0.6)], 3.2, 4.0), colour(FIRE_HOT, 0.35, 0.5, (0, 0.25, 1.2)), board('soft-dot-wide')),
            layer('glow', 'Glow on the ground', stream(16), life(0.4, 0.5), at(0.3), size([(0, 0.6), (0.3, 1.0), (1, 1.1)], 8.0),
                  colour(soft(ORANGE, 0.3), 0.5, 0.6, (0, 0.2, 1.2)), ground('soft-disc', 0.5)),
            layer('embers', 'Embers', stream(110), life(0.6, 1.2), at(0.6, 'disc', radius=1.9),
                  launch('up', (4, 10)), turbulence(5.0, 1.2, 1.5), physics(1.0, 0.8),
                  size([(0, 0.0), (0.1, 1.0), (0.6, 0.6), (1, 0.0)], 0.18, 0.35, stretch=0.04),
                  colour(EMBER, 1.0, 5.0, (0, 0.2, 2.5)), board('pin-dot', facing='velocity')),
            layer('linger', 'Burning trail', stream(40), life(0.9, 1.4), at(0.2, 'disc', radius=1.6),
                  launch('up', (0.5, 1.5)), size([(0, 0.4), (0.3, 1.0), (1, 0.5)], 1.6, 2.6),
                  colour(FIRE_IN_OUT, 0.7, 0.9, (0, 0.1, 0.8)), spin(-10, 10), LOOP, board('fire-loop', soft=0.8)),
            layer('smoke', 'Smoke', stream(10), life(1.4, 2.0), at(2.5, 'disc', radius=1.2), launch('up', (1.5, 3)),
                  physics(0.5, 0.4), size([(0, 0.45), (1, 1.0)], 2.5, 4.0), spin(0, 360, -15, 15),
                  ('flipbook', {'first': 14, 'last': 63}), colour(SMOKE_DARK), board('fire-smoke', blend='alpha', soft=1.0)),
            layer('scorch', 'Burnt trail', stream(14), life(1.6, 2.2), at(0.05, 'disc', radius=1.0), size(FLAT, 2.4, 3.2),
                  colour(hold((1, 1, 1), 0.6, 0.05, 0.6)), spin(), board('ground-scorch', blend='alpha', facing='ground', soft=0.2)),
        ], [dict(light('light', '#ff8a3a', 12.0, 1.5, 16.0, 40), sustain=True)]),
        E(h, 'flame-wave-burn', 'Flame Wave: burn', 30, [
            flash('flash', ORANGE, 3.0, y=1.8, t=0.2, tex='soft-dot-wide', shift=(0, 0.2, 1.2)),
            sparks('sparks', (1.8, 0.8, 0.3), 14, (5, 10), (0.3, 0.6), y=1.6, g=2.0),
            flames('lick', 0, 0, r=0.6, h=0.4, speed=(3, 6), t=(0.4, 0.6), w=(1.5, 2.2), y=0.5),
        ]),
        E(h, 'flare-pillar-warn', 'Flare Pillar: warning', 26, [
            warn_ring('edge', ORANGE, 7.6, 0.6, bright=1.1),
            layer('sigil', 'Sigil', burst(1), life(0.6), at(0.25), size([(0, 0.4), (0.2, 1.0), (1, 1.0)], 6.8),
                  colour([(0, [0, 0, 0, 0]), (0.3, [1.4, 0.5, 0.1, 0.8]), (0.85, [2.0, 0.9, 0.35, 1]), (1, [0.5, 0.1, 0.0, 0])], 1.2, 1.2, (0, 0.25, 2.2)),
                  spin(0, 360, 140), ground('bloom-sigil', 0.4)),
            layer('contract', 'Drawing in', stream(8, 0.45), life(0.3), at(0.35), size([(0, 1.0), (1, 0.15)], 9.0),
                  colour(late(ORANGE), 1.2, 1.2, (0, 0.25, 2.5)), spin(), ground('ring-clean', 0.4)),
            column('heat', (1.8, 0.75, 0.3), 30, 0.5, r=2.6, speed=(8, 14), t=(0.3, 0.45), w=(0.4, 0.7), stretch=0.12, rise=8,
                   bright=(0.6, 1.4), shift=(0, 0.25, 2.0), ramp=late((1.8, 0.75, 0.3))),
            layer('rise', 'Rising sparks', stream(70, 0.5), life(0.4, 0.7), at(0.3, 'disc', radius=3.4),
                  launch('up', (2, 6)), size(TWINKLE, 0.25, 0.45), colour(soft(ORANGE, 0.3), 1.0, 4.0, (0, 0.25, 2.2)), board('pin-dot')),
            pool('glow', ORANGE, 8.0, t=0.6, bright=(0.5, 0.7)),
        ], [sound('hum', 'asset.audio.combat.magic-1', 0.5, 0.6)]),
        E(h, 'flare-pillar-blast', 'Flare Pillar: eruption', 110, [
            shade('shade', 10.0, t=2.0, alpha=0.45, c=(0.06, 0.02, 0.01)),
            flash('flash', (2.0, 1.0, 0.4), 10.0, y=2.5, t=0.35, shift=(0, 0.1, 2.5)),
            shock('shock', ORANGE, 10.0, t=0.45, tex='ring-clean'),
            smear('smear', ORANGE, 9.0, rate=24, dur=0.3),
            scorch('scorch', 8.5, t=2.6),
            pool('glow', ORANGE, 11.0, t=1.2, bright=(0.5, 0.8)),
            layer('body', 'Dark body', stream(16, 1.0), life(0.9, 1.3), ('shape', {'shape': 'cylinder', 'radius': 2.4, 'height': 1.0}),
                  launch('cone', (5, 11), 20), physics(4, 1.2), size([(0, 0.4), (1, 1.0)], 3.0, 7.0),
                  colour([(0, [0.5, 0.18, 0.06, 0]), (0.15, [0.35, 0.1, 0.04, 0.7]), (1, [0.06, 0.04, 0.04, 0])]),
                  spin(0, 360, -40, 40), ('flipbook', {'first': 14, 'last': 63}), board('fire-smoke', blend='alpha', soft=1.0)),
            flames('flames', 70, 1.0, r=2.4, h=0.6, speed=(10, 20), t=(0.6, 1.0), w=(2.8, 4.5), angle=15, bright=(0.7, 1.0),
                   grad=FIRE_IN_OUT),
            column('core', (2.0, 1.1, 0.5), 60, 0.6, r=1.0, speed=(28, 45), t=(0.35, 0.55), w=(1.2, 2.2), stretch=0.12,
                   ramp=WHITE_HOT, bright=(0.6, 1.4)),
            layer('pillar', 'Pillar of flame', stream(60, 0.7), life(0.5, 0.8),
                  ('shape', {'shape': 'cylinder', 'radius': 1.4, 'height': 0.5, 'offset': [0, 0.5, 0]}),
                  launch('up', (12, 22)), physics(6, 1.8), size([(0, 0.5), (0.25, 1.0), (1, 0.7)], 3.0, 5.0),
                  colour(FIRE_IN_OUT, 1.0, 1.3, (0, 0.1, 1.2)), spin(-15, 15), LOOP, board('fire-loop', soft=1.0)),
            shock('shock2', (2.0, 1.0, 0.4), 12.0, t=0.6, tex='ring-thick', time=0.06),
            sparks('sparks', (1.8, 0.8, 0.3), 50, (14, 22), (0.4, 0.9), y=1.5, g=-14, r=0.8),
            motes('embers', (1.6, 0.7, 0.25), 55, 1.4, t=(0.9, 1.7), y=1.5, r=3.0, rise=2.0, speed=(4, 10), turb=4.0),
            smoke('smoke', 10, 1.4, r=2.0, y=4.0, speed=(5, 9), t=(2.0, 2.8), w=(4.0, 9.0), time=0.3),
        ], [light('light', '#ff8a3a', 15.0, 3.0, 22.0, 40), sound('boom', 'asset.audio.combat.shell-1', 1.0, 0.9)]),
        E(h, 'kindle-flare', 'Kindle: flare', 30, [
            layer('wreath', 'Flame wreath', burst(10), life(0.4, 0.6), at(0.4, 'ring', radius=1.4, inner=1.0),
                  launch('up', (2, 4)), size([(0, 0.5), (0.3, 1.0), (1, 0.6)], 1.4, 2.0),
                  colour(FIRE_IN_OUT, 0.7, 1.0, (0, 0.06, 0.6)), spin(-10, 10), LOOP, board('fire-loop', soft=0.6)),
            shock('ring', ORANGE, 4.2, t=0.35, tex='ring-wispy'),
            sparks('sparks', (1.8, 0.8, 0.3), 12, (4, 8), (0.3, 0.5), y=1.4, g=4.0, w=(0.2, 0.35)),
        ]),
        E(h, 'kindled', 'Kindle: burning', 40, [
            layer('lantern', 'Lantern', stream(3), life(0.5, 0.7), at(1.5, follow='emitter'), size([(0, 0.6), (0.3, 1.0), (1, 0.8)], 3.2),
                  colour(soft(ORANGE, 0.3), 0.45, 0.6, (0, 0.2, 1.0)), board('soft-dot-wide')),
            layer('embers', 'Embers', stream(10), life(0.6, 1.1), at(1.0, 'disc', radius=0.8, follow='emitter'),
                  launch('up', (1.5, 3.5)), turbulence(3.0, 1.0, 1.5), size([(0, 0.0), (0.1, 1.0), (1, 0.0)], 0.15, 0.28, stretch=0.03),
                  colour(EMBER, 1.0, 4.0, (0, 0.2, 1.8)), board('pin-dot', facing='velocity')),
        ], loop=True),
        E(h, 'sunlance-gather', 'Sunlance: gathering', 20, [
            layer('drawn', 'Drawn light', burst(36), life(0.24, 0.26), at(2.4, 'sphere', radius=3.5, inner=0.6),
                  launch('outward', (-15, -12)), size([(0, 0.4), (0.6, 1.0), (1, 0.4)], 0.35, 0.7, stretch=0.03),
                  colour(late(SUN), 1.0, 3.0, (0, 0.15, 2.0)), board('pin-dot', facing='velocity')),
            layer('core', 'Core', burst(1), life(0.26), at(2.4), size([(0, 0.2), (0.85, 1.0), (1, 1.4)], 3.5),
                  colour(late(SUN), 1.0, 1.0, (0, 0.1, 2.0)), board('soft-dot-wide')),
        ]),
        E(h, 'sunlance-beam', 'Sunlance: the lance', 44, [
            layer('core', 'White core', burst(36, 0.2), life(0.45), beam(0.0, 1.0, 1.0, 0.04, ends=(1.8, 0.8)),
                  size([(0, 1.0), (0.4, 1.0), (1, 0.0)], 1.0), colour(hold((3.0, 2.8, 2.5), 1.0, 0.02, 0.4), 1.4),
                  ribbon(WAKE)),
            layer('fire', 'Fire sheath', burst(36, 0.2), life(0.6), beam(0.5, 3.0, 3.0, 0.2, ends=(1.8, 0.8)),
                  size([(0, 0.6), (0.2, 1.0), (1, 0.2)], 2.4), colour(hot((1.8, 0.8, 0.3), 0.1), 0.9, 0.9, (0, 0.2, 1.2)),
                  ribbon(WAKE)),
            layer('twist', 'Twisting fire', burst(36, 0.2), life(0.6), beam(0.9, 2.0, -4.0, 0.3, ends=(1.8, 0.8)),
                  size([(0, 0.6), (0.2, 1.0), (1, 0.2)], 1.2), colour(hot((1.8, 0.5, 0.2), 0.1), 0.9, 0.9, (0, 0.2, 1.2)),
                  ribbon(WAKE)),
            layer('arcs', 'Arcs', burst(70, 0.2), life(0.12, 0.35), beam(0.0, 1.0, 1.0, 0.7, ends=(1.8, 0.8)),
                  size(TWINKLE, 0.35, 0.8), colour(hot(SUN, 0.1), 1.0, 4.0, (0, 0.1, 2.5)), spin(), board('star-glint')),
        ]),
        E(h, 'sunlance-blast', 'Sunlance: impact', 110, [
            shade('shade', 11.0, t=1.8, alpha=0.5, c=(0.06, 0.02, 0.01)),
            flash('flash', (2.4, 2.0, 1.5), 8.0, y=2.2, t=0.35, shift=(0, 0.1, 2.0)),
            column('rays', SUN, 130, 0.45, r=0.9, speed=(40, 60), t=(0.3, 0.5), w=(1.0, 2.2), stretch=0.14,
                   ramp=WHITE_HOT, bright=(0.6, 1.6)),
            shock('shock', (2.0, 1.6, 1.2), 12.0, t=0.4, tex='ring-clean'),
            shock('shock2', ORANGE, 14.0, t=0.6, tex='ring-thick', time=0.08),
            flames('flames', 60, 0.6, r=1.6, h=0.6, speed=(6, 14), t=(0.6, 1.0), w=(2.4, 3.8), grad=FIRE_IN_OUT, bright=(0.7, 1.0)),
            sparks('sparks', (2.0, 1.2, 0.6), 70, (14, 26), (0.4, 1.0), y=2.0, g=-12, r=0.8),
            motes('embers', (1.6, 0.8, 0.3), 50, 1.2, t=(0.9, 1.7), y=1.8, r=2.5, rise=2.0, speed=(4, 9), turb=4.0),
            scorch('scorch', 7.5, t=2.8),
            smoke('smoke', 9, 1.2, r=1.5, y=3.0, speed=(4, 8), t=(1.8, 2.6), w=(3.5, 7.0), time=0.25),
        ], [light('light', '#ffd8a0', 17.0, 3.0, 30.0, 30), sound('crack', 'asset.audio.combat.magic-3', 1.0, 0.7),
            sound('boom', 'asset.audio.combat.shell-3', 0.9, 0.8, 2)]),
    ]
    text = {
        f'unit.lanes.{h}.name': 'Emberwing',
        f'unit.lanes.{h}.description': 'Nuker. Burns lines, raises pillars of fire, lances foes.',
        ability_id(h, 'flame-wave') + '.name': 'Flame Wave',
        ability_id(h, 'flame-wave') + '.description': 'A wave of fire rolls forward, burning every enemy in its path for 85/160/235/310.',
        ability_id(h, 'flare-pillar') + '.name': 'Flare Pillar',
        ability_id(h, 'flare-pillar') + '.description': 'After half a second, fire erupts at a point: 80/120/160/200 damage and a 1.6/1.9/2.2/2.5 second stun.',
        ability_id(h, 'kindle') + '.name': 'Kindle',
        ability_id(h, 'kindle') + '.description': 'Each spell cast adds attack and move speed for 12 seconds, stacking three times.',
        ability_id(h, 'sunlance') + '.name': 'Sunlance',
        ability_id(h, 'sunlance') + '.description': 'A lance of sunfire strikes an enemy for 500/700/900 damage.',
    }
    effects += weapon_fx(h, {'path': ('#fff2d0', '#ffffff'), 'tail': ('#ff8a35', '#c23a10'), 'glow': ('#ffb060', '#d04a10'),
                             'drops': ('#ff9a40', '#a02a08'), 'sparkles': ('#fff0c0', '#ffc070')},
                         {'flare': ('#fff0c8', '#ffffff'), 'ring': ('#ff8a35', '#ffffff'), 'drops': ('#ffa040', '#b03a10')}, 1.2)
    k = kit('unit.ants.royal-alchemist', [23, 1], ranged(cells(670), cells(1000), 30), 7.8, 4.6,
            attrs('int', (20, 2.2), (23, 2.0), (30, 3.7)), h, ['flame-wave', 'flare-pillar', 'kindle', 'sunlance'],
            {'flame-wave': ai(20), 'flare-pillar': ai(20), 'kindle': ai(40), 'sunlance': ai(10)},
            weapon_presentation(h))
    return abilities, effects, text, k, {}


# =======================================================================================
# Longshot (plays like Sniper): Burr Rain, Pinpoint, Steady Aim, Long Shot.
# =======================================================================================
def longshot():
    h = 'longshot'
    e = lambda n: effect_id(h, n)  # noqa: E731
    rain = cells(450)
    abilities = {
        'burr-rain': {
            'activation': 'targeted',
            'persistent': {'durationTicks': ticks(10), 'intervalTicks': 40, 'anchor': 'point', 'delayTicks': 48},
            'ranks': ranks_of({'sting': [25, 40, 55, 70], 'slow': [-120, -180, -240, -300], 'mana': [50] * 4,
                               'cooldown': [ticks(15), ticks(14), ticks(13), ticks(12)]}),
            'targeting': targeting('point', ['enemy'], cells(1800), radius=rain, visible=False),
            'cast': cast(12, 12, rp('mana'), rp('cooldown')),
            'onRelease': [damage(rp('sting')),
                          status('peppered', 50, lifetime='instance', rankedModifiers={'moveSpeedPermille': rp('slow')}),
                          {'op': 'vision', 'id': 'sight', 'target': 'point', 'amount': 44, 'radius': whole(rain),
                           'ignoreTerrain': False, 'endsWithCaster': False}],
            'presentation': {'animations': anims('aim', release='attack', recover='idle', fallback='attack'), 'effects': [
                bind('mark', e('burr-rain-mark'), 'released', 'target'),
                bind('area', e('burr-rain-area'), 'impact', 'target'),
                bind('volley', e('burr-rain-volley'), 'impact', 'target'),
                bind('volleys', e('burr-rain-volley'), 'wave', 'target')]}},
        'pinpoint': dict(passive_shell(), **{
            'ranks': ranks_of({'bonus': [20, 50, 80, 110]}),
            'triggers': [{'id': 'pin', 'event': 'weaponHit', 'chancePermille': 400, 'operations': [
                damage(rp('bonus'), kind='hero'),
                {'op': 'pull', 'target': 'target', 'amount': 50, 'toward': 'caster', 'away': True, 'durationTicks': 4,
                 'minDistance': 0},
                status('staggered', 20, modifiers={'moveSpeedPermille': -500})]}],
            'presentation': {'animations': anims('idle'), 'effects': [
                bind('hit', e('pinpoint-hit'), 'statusApplied', status='staggered')]}}),
        'steady-aim': {
            'activation': 'targeted',
            'ranks': ranks_of({'reach': [1, 3, 4, 6], 'more': [2, 3, 3, 4], 'mana': [50] * 4,
                               'cooldown': [ticks(20), ticks(18), ticks(16), ticks(14)]}),
            'targeting': targeting('self', ['ally']),
            'innate': [status('eye', 0, target='caster', polarity='positive', dispel=False, lifetime='untilDeath',
                              rankedModifiers={'attackRange': rp('reach')})],
            'cast': cast(0, 16, rp('mana'), rp('cooldown')),
            'onRelease': [status('aiming', ticks(4), target='caster', polarity='positive', dispel=True,
                                 modifiers={'moveSpeedPermille': -300}, rankedModifiers={'attackRange': rp('more')})],
            'presentation': {'animations': anims('aim', recover='aim', fallback='idle'), 'effects': [
                bind('aim', e('steady-aim'), 'statusApplied', status='aiming', lasting=True)]}},
        'long-shot': {
            'activation': 'targeted',
            'delivery': {'kind': 'projectile', 'speed': cells(2500)},
            'ranks': ranks_of({'damage': [320, 485, 650], 'mana': [175, 225, 275],
                               'cooldown': [ticks(20), ticks(15), ticks(10)]}),
            'targeting': targeting('unit', ['enemy'], cells(3000), filter_={'heroes': True}),
            'cast': cast(80, 30, rp('mana'), rp('cooldown')),
            'onRelease': [damage(rp('damage')), status('shaken', 8, stun=True)],
            'presentation': {'animations': anims('snipe', recover='idle', fallback='attack'), 'push': 12, 'effects': [
                bind('aim', e('long-shot-aim'), 'accepted', 'caster'),
                bind('muzzle', e('long-shot-muzzle'), 'released', 'caster'),
                bind('flight', e('long-shot-flight'), 'projectile', 'caster', delivery=True),
                bind('blast', e('long-shot-blast'), 'impact', 'target')]}},
    }
    tracer = (2.0, 1.1, 0.5)
    effects = [
        E(h, 'burr-rain-mark', 'Burr Rain: marked ground', 52, [
            layer('reticle', 'Target ring', burst(1), life(1.3), at(0.3), size([(0, 1.2), (0.25, 1.0), (1, 1.0)], 13.0),
                  colour([(0, [0, 0, 0, 0]), (0.15, [1.4, 0.5, 0.15, 0.8]), (0.85, [1.4, 0.5, 0.15, 0.8]), (1, [0, 0, 0, 0])], 0.7, 0.7, (0, 0.2, 1.2)),
                  spin(0, 360, 30), ground('ring-clean', 0.4)),
            layer('contract', 'Closing', stream(4, 1.0), life(0.5), at(0.35), size([(0, 1.0), (1, 0.2)], 13.0),
                  colour(late(ORANGE), 0.7, 0.7, (0, 0.2, 1.4)), spin(), ground('ring-wispy', 0.4)),
            layer('falling', 'Burrs falling', stream(30, 1.0, 0.4), life(0.35, 0.45), at(12.0, 'disc', radius=5.5),
                  launch('axis', (26, 32), axis=(0.2, -1, 0)), size(FLAT, 0.5, 0.7, stretch=0.06),
                  colour(hot(tracer, 0.2), 1.2, 2.5, (0, 0.2, 1.6)), board('soft-dot-tight', facing='velocity')),
        ]),
        E(h, 'burr-rain-area', 'Burr Rain: peppered ground', 400, [
            layer('haze', 'Dust haze', stream(5), life(2.0, 3.0), at(0.8, 'disc', radius=5.5), launch('up', (0.2, 0.8)),
                  turbulence(1.0, 3.0, 0.5), size([(0, 0.5), (1, 1.2)], 3.0, 6.0), spin(0, 360, -15, 15),
                  ('flipbook', {'first': 14, 'last': 63}), colour(matter(DUST, 0.32)), board('fire-smoke', blend='alpha', soft=1.2)),
            layer('rim', 'Edge', stream(0.8), life(2.6, 3.0), at(0.3), size([(0, 0.97), (1, 1.0)], 12.8),
                  colour(hold(ORANGE, 0.7, 0.2, 0.7), 0.6, 0.7, (0, 0.2, 1.2)), spin(0, 360, 15), ground('ring-wispy', 0.4)),
            layer('pits', 'Pocked ground', stream(4), life(2.5, 3.5), at(0.05, 'disc', radius=5.5), size(FLAT, 1.0, 1.8),
                  colour(hold((1, 1, 1), 0.55, 0.05, 0.6)), spin(), board('ground-scorch', blend='alpha', facing='ground', soft=0.15)),
        ]),
        E(h, 'burr-rain-volley', 'Burr Rain: volley', 40, [
            layer('burr', 'Burrs', stream(90, 0.45), life(0.6, 0.8), at(14.0, 'disc', radius=5.5),
                  launch('axis', (30, 36), axis=(0.2, -1, 0)), physics(-20), bounce(0.0, 1.0, 'die'),
                  ('emit', {'when': 'bounce', 'count': [1, 1], 'chance': 1.0}, 'hit'),
                  size(FLAT, 0.7, 1.0, stretch=0.07), colour(hold((2.2, 1.3, 0.6), 1.0, 0.05, 1.0), 1.5, 3.0, (0, 0.25, 1.8)),
                  board('soft-dot-tight', facing='velocity')),
            layer('pop', 'Pop', on('burr', 'hit', spray=0.06, rate=160), life(0.2, 0.35), launch('random', (4, 8)),
                  physics(-6, 3.0), size([(0, 0.4), (0.08, 1.0), (1, 0.0)], 0.4, 0.7, stretch=0.04),
                  colour(hot((1.8, 0.8, 0.3), 0.08), 1.0, 3.0, (0, 0.2, 2.5)), board('pin-dot', facing='velocity')),
            layer('flash', 'Burst', on('burr', 'hit'), life(0.2), size(POP, 2.6),
                  colour(hot((1.9, 0.9, 0.4), 0.1), 1.0, 1.0, (0, 0.2, 2.5)), spin(), board('soft-dot-wide')),
            layer('ring', 'Ring', on('burr', 'hit'), life(0.25), at(0.2), size([(0, 0.2), (1, 1.0)], 1.8),
                  colour(hot(ORANGE, 0.1), 1.0, 1.0, (0, 0.2, 2.0)), spin(), ground('ring-clean', 0.3)),
            layer('puff', 'Puff', on('burr', 'hit'), life(0.6, 0.9), launch('up', (0.5, 1.5)),
                  size([(0, 0.5), (1, 1.2)], 1.6, 2.4), ('flipbook', {'first': 14, 'last': 63}), colour(matter(DUST, 0.45)),
                  board('fire-smoke', blend='alpha', soft=0.6)),
            layer('edge', 'Edge flash', burst(1, 0.5), life(0.45), at(0.3), size([(0, 0.96), (1, 1.0)], 12.8),
                  colour(hot(ORANGE, 0.15), 0.9, 0.9, (0, 0.2, 1.6)), spin(), ground('ring-thick', 0.4)),
        ], [sound('patter', 'asset.audio.combat.pierce-3', 0.45, 0.8, 12)]),
        E(h, 'pinpoint-hit', 'Pinpoint: headshot', 30, [
            flash('flash', (2.0, 1.3, 0.8), 3.4, y=CHEST, t=0.2),
            shock('ring', ORANGE, 3.0, t=0.3, tex='ring-clean'),
            sparks('sparks', (1.8, 0.9, 0.4), 16, (7, 12), (0.2, 0.4), y=CHEST),
            splash('blood', 6, y=CHEST, speed=(3, 6)),
        ], [sound('crack', 'asset.audio.combat.pierce-2', 0.8, 1.1)]),
        E(h, 'steady-aim', 'Steady Aim: focused', 40, [
            layer('ring', 'Stance ring', stream(1.2), life(1.4), at(0.3, follow='emitter'), size([(0, 1.0), (1, 0.85)], 3.6),
                  colour(hold(ORANGE, 0.6, 0.2, 0.6), 0.6, 0.6, (0, 0.2, 1.0)), spin(), ground('ring-clean', 0.4)),
            layer('focus', 'Focus', stream(16), life(0.5, 0.7), at(1.8, 'sphere', radius=2.0, inner=0.7, follow='emitter'),
                  launch('outward', (-3, -2)), size(TWINKLE, 0.18, 0.32), colour(late((1.6, 0.9, 0.4)), 1.0, 3.0, (0, 0.2, 1.4)),
                  board('pin-dot')),
            layer('eye', 'Steady eye', stream(3), life(0.4), at(2.0, follow='emitter'), size(FLAT, 1.6),
                  colour(soft((1.6, 0.8, 0.3), 0.3), 0.5, 0.7, (0, 0.2, 1.0)), board('soft-dot-wide')),
        ], loop=True),
        E(h, 'long-shot-aim', 'Long Shot: taking aim', 80, [
            layer('sight', 'Sight line', burst(32), life(2.0), beam(0.0, 1.0, 1.0, 0.03, ends=(1.6, 0.8)),
                  size([(0, 0.3), (0.1, 1.0), (0.9, 1.0), (1, 0.5)], 0.22),
                  colour([(0, [1.8, 0.35, 0.15, 0]), (0.15, [1.8, 0.35, 0.15, 0.7]), (0.85, [2.2, 0.6, 0.3, 1.0]), (1, [2.2, 0.6, 0.3, 0])], 1.0),
                  ribbon(WAKE)),
            layer('ends', 'Sight glints', burst(2), life(2.0), beam(ends=(1.6, 0.8)), size(TWINKLE, 0.8, 1.2),
                  colour(late((2.0, 0.6, 0.3)), 1.0, 1.0, (0, 0.2, 1.5)), spin(0, 360, 90), board('star-glint')),
            layer('gather', 'Gathering', stream(30, 1.9), life(0.4, 0.5), at(1.8, 'sphere', radius=2.5, inner=0.6),
                  launch('outward', (-6, -4)), size([(0, 0.4), (0.6, 1.0), (1, 0.4)], 0.2, 0.4, stretch=0.03),
                  colour(late((1.8, 0.8, 0.35)), 1.0, 3.0, (0, 0.2, 1.8)), board('pin-dot', facing='velocity')),
            layer('stance', 'Stance', burst(1), life(2.0), at(0.3), size([(0, 1.0), (0.9, 0.35), (1, 0.3)], 6.0),
                  colour(late(ORANGE), 0.7, 0.7, (0, 0.2, 1.4)), spin(0, 360, 40), ground('ring-thick', 0.4)),
        ]),
        E(h, 'long-shot-muzzle', 'Long Shot: the shot', 50, [
            flash('flash', (2.2, 1.6, 0.9), 6.5, y=1.8, t=0.18, shift=(0, 0.1, 3.0)),
            sparks('sparks', (2.0, 1.0, 0.45), 26, (12, 20), (0.2, 0.45), y=1.8, g=-6, drag=3.0),
            shock('ring', (1.8, 1.0, 0.6), 7.0, t=0.35, tex='ring-wispy'),
            layer('smoke', 'Gun smoke', burst(10), life(1.2, 1.8), at(1.8, 'sphere', radius=0.6), launch('outward', (2, 5)),
                  physics(0.8, 1.8), size([(0, 0.4), (1, 1.2)], 2.0, 3.6), spin(0, 360, -30, 30),
                  ('flipbook', {'first': 14, 'last': 63}), colour(SMOKE_DARK), board('fire-smoke', blend='alpha', soft=0.8)),
            layer('dust', 'Recoil dust', burst(8), life(0.6, 0.9), at(0.4, 'ring', radius=1.0), launch('outward', (5, 9)),
                  physics(0.5, 2.5), size([(0, 0.5), (1, 1.2)], 1.4, 2.2), ('flipbook', {'first': 14, 'last': 63}),
                  colour(matter(DUST, 0.4)), board('fire-smoke', blend='alpha', soft=0.6)),
        ], [light('light', '#ffb060', 10.0, 2.0, 18.0, 8), sound('bang', 'asset.audio.combat.shell-2', 1.0, 1.1)]),
        E(h, 'long-shot-flight', 'Long Shot: tracer', 40, [
            layer('head', 'Slug', stream(30), life(0.1, 0.14), at(1.8), size(FLAT, 1.0),
                  colour(hold((3.0, 2.4, 1.6), 1.0, 0.1, 0.9)), board('soft-dot-tight')),
            trail('tracer', tracer, 0.6, rate=140, t=(0.3, 0.4), y=1.8, bright=1.4, shift=(0, 0.2, 1.6), name='Tracer'),
            layer('smoke', 'Smoke trail', stream(40), life(0.8, 1.2), at(1.8, 'sphere', radius=0.2), launch('random', (0.2, 0.8)),
                  physics(0.5, 1.0), size([(0, 0.3), (1, 1.0)], 0.8, 1.4), spin(0, 360, -30, 30),
                  ('flipbook', {'first': 14, 'last': 63}), colour(matter((0.45, 0.42, 0.4), 0.3)),
                  board('fire-smoke', blend='alpha', soft=0.5)),
            layer('sparks', 'Shed sparks', stream(40), life(0.2, 0.4), at(1.8), launch('random', (1, 3)), physics(-4, 2.0),
                  size([(0, 0.3), (0.1, 1.0), (1, 0.0)], 0.15, 0.25, stretch=0.03), colour(EMBER, 1.0, 4.0, (0, 0.2, 2.0)),
                  board('pin-dot', facing='velocity')),
        ]),
        E(h, 'long-shot-blast', 'Long Shot: impact', 80, [
            shade('shade', 7.0, t=1.2, alpha=0.4, c=(0.05, 0.02, 0.01)),
            flash('flash', (2.4, 1.8, 1.1), 9.0, y=CHEST, t=0.25, shift=(0, 0.1, 3.0)),
            shock('ring', (1.8, 0.9, 0.4), 8.0, t=0.4, tex='ring-clean'),
            sparks('sparks', (2.0, 1.0, 0.45), 50, (12, 22), (0.3, 0.8), y=CHEST, g=-14),
            splash('blood', 16, y=CHEST, speed=(5, 10)),
            debris('chips', 6, c=(0.3, 0.26, 0.22), y=1.0),
            smoke('smoke', 12, 0.4, r=0.8, y=CHEST, speed=(2, 5), t=(1.2, 1.8), w=(2.0, 3.5), angle=60, shape='sphere'),
        ], [light('light', '#ffb060', 10.0, 2.0, 16.0, 10), sound('hit', 'asset.audio.combat.shell-3', 1.0, 1.0)]),
    ]
    text = {
        f'unit.lanes.{h}.name': 'Longshot',
        f'unit.lanes.{h}.description': 'Marksman. Peppers ground, outranges all, snipes heroes.',
        ability_id(h, 'burr-rain') + '.name': 'Burr Rain',
        ability_id(h, 'burr-rain') + '.description': 'Burrs rain on an area for 10 seconds: 25/40/55/70 damage a second and 12/18/24/30% slower.',
        ability_id(h, 'pinpoint') + '.name': 'Pinpoint',
        ability_id(h, 'pinpoint') + '.description': '40% chance to strike for 20/50/80/110 more, knock the target back and slow it.',
        ability_id(h, 'steady-aim') + '.name': 'Steady Aim',
        ability_id(h, 'steady-aim') + '.description': 'More attack range. Cast for even more range for 4 seconds, moving slower.',
        ability_id(h, 'long-shot') + '.name': 'Long Shot',
        ability_id(h, 'long-shot') + '.description': 'Aims for 2 seconds, then shoots an enemy hero from afar for 320/485/650 damage.',
    }
    effects += weapon_fx(h, {'path': ('#fff6e0', '#ffffff'), 'tail': ('#ffc070', '#8a5a30'), 'glow': ('#ffd090', '#c06a20'),
                             'drops': ('#c8a070', '#6a4a2a'), 'sparkles': ('#fff0c0', '#ffd080')},
                         {'flare': ('#fff0d0', '#ffffff'), 'ring': ('#ffc070', '#ffffff'), 'drops': ('#b08050', '#5a3a1a')}, 0.8)
    k = kit('unit.ants.royal-alchemist', [15, 0], ranged(cells(550), cells(3000), 7, 14), 7.6, 4.8,
            attrs('agi', (19, 2.0), (24, 3.0), (15, 2.6)), h, ['burr-rain', 'pinpoint', 'steady-aim', 'long-shot'],
            {'burr-rain': ai(20), 'pinpoint': ai(40), 'steady-aim': ai(40, threat=10), 'long-shot': ai(20)},
            weapon_presentation(h))
    return abilities, effects, text, k, {}


# The ranged heroes' attacks: the royal alchemist's nectar flight and hit, in each hero's
# own colours (legacy layers: weapon flights follow the authoritative shot).
def weapon_fx(hero, flight, hit, scale=1.0):
    """`flight`/`hit`: {layer id: (colour, accent)} over the base nectar effects."""
    out = []
    for source, name, colours, title in (('royal-nectar-flight', 'bolt', flight, 'attack bolt'),
                                         ('nectar-hit', 'bolt-hit', hit, 'attack hit')):
        d = json.load(open(os.path.join(ROOT, 'base', 'effects', 'ants', 'kit', source + '.json')))
        d['id'] = effect_id(hero, name)
        d['name'] = f'{hero.replace("-", " ").title()}: {title}'
        d['description'] = ''
        for l in d['layers']:
            if l['id'] in colours:
                l['colour'], l['accent'] = colours[l['id']]
            l['size'] = round(l['size'] * scale, 3)
        out.append(d)
    return out


def weapon_presentation(hero):
    return {'projectile': None, 'projectileSocket': None, 'launchEffect': effect_id(hero, 'bolt'),
            'impactEffect': effect_id(hero, 'bolt-hit')}


MAKERS = {'gorgemaw': gorgemaw, 'rime-moth': rime_moth, 'rendhorn': rendhorn, 'scythe-dancer': scythe_dancer,
          'emberwing': emberwing, 'longshot': longshot}

if __name__ == '__main__':
    lib.main(MAKERS)
