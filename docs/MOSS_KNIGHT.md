# Moss Knights in Greenpath

| Source room | Placements | Starting state |
| --- | ---: | --- |
| Fungus1_21 | 3 | The patrol and two dormant knights. One dormant knight belongs to the battle. |
| Fungus1_32 | 2 | The arena opponent and the knight that replaces him after the arena is won. They share a position. |
| Fungus1_26 | 1 | Watching the Lake of Unn from the pier. |

## The lakeside sentry

The original sentry at level154:3852 has 50 HP. Its enabled Control tree enters Lake through the Lakeside flag. In Lake the walker stops and the knight faces left. Lake Idle loops six frames at 12 frames per second. Taking damage, horizontal recoil or entering sight within Lake Range starts the alert and shield sequence. A wall blocks the range check. Damage can wake the knight from outside that range.

The ray starts at the child object's pivot, 1,376 Q16 units right of the parent. The source collider and Control and Lake Range state machines are checked by the cooker. The host tests cover a blocked sight line, an unblocked approach, an out-of-range approach and a hit through the blocked line.

## Storage and regression checks

All three room banks must produce the same sprite cuts and animation tables. Each scene has its own anchor. The source checks reject changed geometry and new animation events. Lake Idle occupies the last body slot before the attack effects. Tests should exercise the Greenpath arena and the pre-Hornet duel as well as the lake because these fights share the table.

A lake test should approach the pier from Fungus1_25, wait at x = 65 until the title fades, then approach x = 61.3 before withdrawing. Verify the five bird perches first and inspect the lake idle and shield captures. A missing actor makes the initial pier check fail even if the surrounding scenery looks correct.
