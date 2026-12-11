at 137.70 20.39
walk 137.42
walk 136.99   # run-up
walk 137.42   # take-off
hold right+cross for 12
hold right for 4
wait until HK_WALK_READY == 1 timeout 300
fight 3
clear mound-escape-b2-h002-arc 132.490 25.390 138.25 139.25
loop mound-escape-b2-h002 until expr (abs(i32(HK_PLAYER_X) - 8682865) <= 58982 || (i32(HK_PLAYER_X) >= 8532787 && i32(HK_PLAYER_X) <= 8858377)) && abs(i32(HK_PLAYER_Y) - 1663959) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 8633943 && i32(HK_PLAYER_X) <= 9030292 && abs(i32(HK_PLAYER_Y) - 1205248) <= 19661   # mound-escape-b2-h002: back from the floor at y 18.39 (x 131.8 to 137.7)
walk 136.76   # run-up
walk 137.19   # take-off
hold right+cross for 12
hold right for 4
wait until HK_WALK_READY == 1 timeout 300
walk 138.58
end
if expr i32(HK_PLAYER_X) >= 8374430 && i32(HK_PLAYER_X) <= 8535089 && abs(i32(HK_PLAYER_Y) - 940416) <= 19661   # mound-escape-b2-h002: back from the floor at y 14.35 (x 127.8 to 130.2)
walk 129.20   # run-up
walk 129.63   # take-off
hold right+cross for 24
hold right for 14
wait until HK_WALK_READY == 1 timeout 300
walk 135.35
walk 134.92   # run-up
walk 135.35   # take-off
hold right+cross for 12
hold right for 13
wait until HK_WALK_READY == 1 timeout 300
walk 138.53
end
walk 138.30
walk 138.73   # run-up
walk 138.30   # take-off
hold left+cross for 34
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b2-h003-arc 129.170 27.390 130.75 134.62
loop mound-escape-b2-h003 until expr (abs(i32(HK_PLAYER_X) - 8465285) <= 58982 || (i32(HK_PLAYER_X) >= 8139571 && i32(HK_PLAYER_X) <= 8532017)) && abs(i32(HK_PLAYER_Y) - 1795031) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 8631703 && i32(HK_PLAYER_X) <= 9030861 && abs(i32(HK_PLAYER_Y) - 1205248) <= 19661   # mound-escape-b2-h003: back from the floor at y 18.39 (x 131.8 to 137.8)
walk 135.06   # run-up
walk 135.49   # take-off
hold right+cross for 12
hold right for 12
wait until HK_WALK_READY == 1 timeout 300
walk 138.54
walk 138.97   # run-up
walk 138.54   # take-off
hold left+cross for 34
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 9030563 && i32(HK_PLAYER_X) <= 9161933 && abs(i32(HK_PLAYER_Y) - 1336320) <= 19661   # mound-escape-b2-h003: back from the floor at y 20.39 (x 137.8 to 139.8)
walk 138.55   # run-up
walk 138.12   # take-off
hold left+cross for 28
hold left for 9
wait until HK_WALK_READY == 1 timeout 300
walk 132.90
end
walk 132.92   # run-up
walk 132.49   # take-off
hold left+cross for 12
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b2-h004-arc 127.250 32.240 124.75 129.64
loop mound-escape-b2-h004 until expr (abs(i32(HK_PLAYER_X) - 8339456) <= 58982 || (i32(HK_PLAYER_X) >= 8236464 && i32(HK_PLAYER_X) <= 8442448)) && abs(i32(HK_PLAYER_Y) - 2112881) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 8532787 && i32(HK_PLAYER_X) <= 8864862 && abs(i32(HK_PLAYER_Y) - 1664000) <= 19661   # mound-escape-b2-h004: back from the floor at y 25.39 (x 130.2 to 135.2)
walk 132.60   # run-up
walk 132.17   # take-off
hold left+cross for 12
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
end
walk 129.17   # take-off
hold cross for 14
hold left+cross for 10
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b2-h005-arc 131.820 37.510 126.23 128.27
loop mound-escape-b2-h005 until expr (abs(i32(HK_PLAYER_X) - 8638956) <= 58982 || (i32(HK_PLAYER_X) >= 8563159 && i32(HK_PLAYER_X) <= 8723818)) && abs(i32(HK_PLAYER_Y) - 2458255) <= 19661 max 6 timeout 1800
if expr i32(HK_PLAYER_X) >= 8139571 && i32(HK_PLAYER_X) <= 8532876 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-b2-h005: back from the floor at y 27.39 (x 124.2 to 130.2)
walk 125.03   # take-off
hold cross for 10
hold right+cross for 14
hold right for 8
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8533115 && i32(HK_PLAYER_X) <= 8866009 && abs(i32(HK_PLAYER_Y) - 1664000) <= 19661   # mound-escape-b2-h005: back from the floor at y 25.39 (x 130.3 to 135.2)
walk 130.81
walk 131.24   # run-up
walk 130.81   # take-off
hold left+cross for 12
hold left for 4
wait until HK_WALK_READY == 1 timeout 300
walk 129.14   # take-off
hold cross for 14
hold left+cross for 10
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8634361 && i32(HK_PLAYER_X) <= 9030710 && abs(i32(HK_PLAYER_Y) - 1205248) <= 19661   # mound-escape-b2-h005: back from the floor at y 18.39 (x 131.8 to 137.7)
walk 135.53
walk 135.10   # run-up
walk 135.53   # take-off
hold right+cross for 12
hold right for 12
wait until HK_WALK_READY == 1 timeout 300
walk 138.30
walk 138.73   # run-up
walk 138.30   # take-off
hold left+cross for 34
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
walk 132.92   # run-up
walk 132.49   # take-off
hold left+cross for 12
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
walk 129.17   # take-off
hold cross for 14
hold left+cross for 10
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
end
clear mound-escape-b2-h005-tight 131.820 37.510 126.23 128.27
heal
walk 127.25   # take-off
hold cross for 6
hold right+cross for 28
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b2-h006-arc 127.250 42.750 131.21 132.56
loop mound-escape-b2-h006 until expr (abs(i32(HK_PLAYER_X) - 8339456) <= 58982 || (i32(HK_PLAYER_X) >= 8263659 && i32(HK_PLAYER_X) <= 8451513)) && abs(i32(HK_PLAYER_Y) - 2801664) <= 19661 max 6 timeout 1800
if expr i32(HK_PLAYER_X) >= 8139571 && i32(HK_PLAYER_X) <= 8532837 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-b2-h006: back from the floor at y 27.39 (x 124.2 to 130.2)
walk 129.74
walk 129.74   # take-off
hold cross for 10
hold left+cross for 14
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
walk 127.25   # take-off
hold cross for 6
hold right+cross for 28
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8230510 && i32(HK_PLAYER_X) <= 8436494 && abs(i32(HK_PLAYER_Y) - 2112635) <= 19661   # mound-escape-b2-h006: back from the floor at y 32.24 (x 125.6 to 128.7)
walk 127.71   # take-off
hold cross for 10
hold right+cross for 24
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8533076 && i32(HK_PLAYER_X) <= 8865970 && abs(i32(HK_PLAYER_Y) - 1664000) <= 19661   # mound-escape-b2-h006: back from the floor at y 25.39 (x 130.3 to 135.2)
walk 132.61
walk 133.04   # run-up
walk 132.61   # take-off
hold left+cross for 12
hold left for 13
wait until HK_WALK_READY == 1 timeout 300
walk 129.15   # take-off
hold cross for 14
hold left+cross for 10
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
walk 127.25   # take-off
hold cross for 6
hold right+cross for 28
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8895676 && i32(HK_PLAYER_X) <= 9292025 && abs(i32(HK_PLAYER_Y) - 2188288) <= 19661   # mound-escape-b2-h006: back from the floor at y 33.39 (x 135.8 to 141.7)
walk 135.79
drop 130.67 25.39
walk 131.10   # run-up
walk 130.67   # take-off
hold left+cross for 12
hold left for 4
wait until HK_WALK_READY == 1 timeout 300
walk 129.14   # take-off
hold cross for 14
hold left+cross for 10
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
walk 127.25   # take-off
hold cross for 6
hold right+cross for 28
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
end
clear mound-escape-b2-h006-tight 127.250 42.750 131.21 132.56
heal
walk 131.82   # take-off
hold cross for 6
hold left+cross for 28
hold left for 5
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b2-h007-arc 122.550 47.390 126.64 128.41
loop mound-escape-b2-h007 until expr (abs(i32(HK_PLAYER_X) - 8031437) <= 58982 || (i32(HK_PLAYER_X) >= 7719950 && i32(HK_PLAYER_X) <= 8143494)) && abs(i32(HK_PLAYER_Y) - 3105751) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 8139571 && i32(HK_PLAYER_X) <= 8532876 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-b2-h007: back from the floor at y 27.39 (x 124.2 to 130.2)
walk 125.17
walk 125.17   # take-off
hold cross for 14
hold right+cross for 10
hold right for 8
wait until HK_WALK_READY == 1 timeout 300
walk 127.13   # take-off
hold cross for 6
hold right+cross for 28
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
walk 131.70   # take-off
hold cross for 6
hold left+cross for 28
hold left for 5
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8533115 && i32(HK_PLAYER_X) <= 8866009 && abs(i32(HK_PLAYER_Y) - 1664000) <= 19661   # mound-escape-b2-h007: back from the floor at y 25.39 (x 130.3 to 135.2)
walk 130.81
walk 131.24   # run-up
walk 130.81   # take-off
hold left+cross for 12
hold left for 4
wait until HK_WALK_READY == 1 timeout 300
walk 129.14   # take-off
hold cross for 14
hold left+cross for 10
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
walk 127.25   # take-off
hold cross for 6
hold right+cross for 28
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
walk 131.82   # take-off
hold cross for 6
hold left+cross for 28
hold left for 5
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8230549 && i32(HK_PLAYER_X) <= 8436533 && abs(i32(HK_PLAYER_Y) - 2112635) <= 19661   # mound-escape-b2-h007: back from the floor at y 32.24 (x 125.6 to 128.7)
walk 126.47
walk 126.04   # run-up
walk 126.47   # take-off
hold right+cross for 34
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
walk 131.86   # take-off
hold cross for 6
hold left+cross for 28
hold left for 5
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8569375 && i32(HK_PLAYER_X) <= 8720969 && abs(i32(HK_PLAYER_Y) - 2458229) <= 19661   # mound-escape-b2-h007: back from the floor at y 37.51 (x 130.8 to 133.0)
walk 131.91   # take-off
hold cross for 6
hold left+cross for 28
hold left for 5
wait until HK_WALK_READY == 1 timeout 300
end
walk 127.68   # run-up
walk 127.25   # take-off
hold left+cross for 24
hold left for 10
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b2-h008-arc 113.150 45.160 118.35 123.71
loop mound-escape-b2-h008 until expr (abs(i32(HK_PLAYER_X) - 7415398) <= 58982 || (i32(HK_PLAYER_X) >= 7339601 && i32(HK_PLAYER_X) <= 7500260)) && abs(i32(HK_PLAYER_Y) - 2959606) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 6763315 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 2647040) <= 19661   # mound-escape-b2-h008: back from the floor at y 40.39 (x 103.2 to 117.8)
walk 117.15   # take-off
hold cross for 6
hold left+cross for 18
hold left for 9
wait until HK_WALK_READY == 1 timeout 300
walk 113.97
walk 113.54   # run-up
walk 113.97   # take-off
hold right+cross for 20
hold right for 20
wait until HK_WALK_READY == 1 timeout 300
walk 119.07   # run-up
walk 119.50   # take-off
hold right+cross for 5
hold right for 14
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8139571 && i32(HK_PLAYER_X) <= 8530598 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-b2-h008: back from the floor at y 27.39 (x 124.2 to 130.1)
walk 125.28
walk 125.28   # take-off
hold cross for 14
hold right+cross for 10
hold right for 8
wait until HK_WALK_READY == 1 timeout 300
walk 127.13   # take-off
hold cross for 6
hold right+cross for 28
hold right for 5
wait until HK_WALK_READY == 1 timeout 300
walk 131.70   # take-off
hold cross for 6
hold left+cross for 28
hold left for 5
wait until HK_WALK_READY == 1 timeout 300
walk 127.56   # run-up
walk 127.13   # take-off
hold left+cross for 24
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 8261159 && i32(HK_PLAYER_X) <= 8449013 && abs(i32(HK_PLAYER_Y) - 2801405) <= 19661   # mound-escape-b2-h008: back from the floor at y 42.75 (x 126.1 to 128.9)
walk 127.64   # run-up
walk 127.21   # take-off
hold left+cross for 24
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
end
walk 122.98   # run-up
walk 122.55   # take-off
hold left+cross for 34
hold left for 34
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
walk 112.04
drop 108.30 40.39
fight 3
clear mound-escape-b2-h010-arc 99.870 40.650 103.75 117.25
loop mound-escape-b2-h010 until expr (abs(i32(HK_PLAYER_X) - 6545080) <= 58982 || (i32(HK_PLAYER_X) >= 6370099 && i32(HK_PLAYER_X) <= 6606029)) && abs(i32(HK_PLAYER_Y) - 2664038) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 6605639 && i32(HK_PLAYER_X) <= 6766298 && abs(i32(HK_PLAYER_Y) - 2712576) <= 19661   # mound-escape-b2-h010: back from the floor at y 41.39 (x 100.8 to 103.2)
walk 101.81
walk 101.38   # run-up
walk 101.81   # take-off
hold right+cross for 16
hold right for 28
wait until HK_WALK_READY == 1 timeout 300
end
walk 108.73   # run-up
walk 108.30   # take-off
hold left+cross for 34
hold left for 27
wait until HK_WALK_READY == 1 timeout 300
end
wait 2
wait until HK_GAME_MODE == 1 timeout 1800
