at 87.50 6.39
clear mound-escape-b1-h001-arc 94.970 6.390 87.50 98.62
loop mound-escape-b1-h001 until expr (abs(i32(HK_PLAYER_X) - 6223954) <= 58982 || (i32(HK_PLAYER_X) >= 5714739 && i32(HK_PLAYER_X) <= 6499181)) && abs(i32(HK_PLAYER_Y) - 418775) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 6502221 && i32(HK_PLAYER_X) <= 8244429 && abs(i32(HK_PLAYER_Y) - 353280) <= 19661   # mound-escape-b1-h001: back from the floor at y 5.39 (x 99.3 to 125.8)
walk 100.25   # run-up
walk 99.82   # take-off
hold left+cross for 8
hold left for 13
wait until HK_WALK_READY == 1 timeout 300
walk 96.64
walk 97.07   # run-up
walk 96.64   # take-off
hold left+cross for 34
hold left for 27
wait until HK_WALK_READY == 1 timeout 300
end
walk 87.78
walk 87.78   # take-off
hold right+cross for 24
hold right for 28
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b1-h002-arc 103.820 5.390 87.75 98.62
loop mound-escape-b1-h002 until expr (abs(i32(HK_PLAYER_X) - 6803948) <= 58982 || (i32(HK_PLAYER_X) >= 6501526 && i32(HK_PLAYER_X) <= 8244429)) && abs(i32(HK_PLAYER_Y) - 353239) <= 19661 max 3 timeout 900
walk 94.54   # run-up
walk 94.97   # take-off
hold right+cross for 34
hold right for 30
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b1-h003-arc 111.710 5.390 99.76 125.25
loop mound-escape-b1-h003 until expr (abs(i32(HK_PLAYER_X) - 7321027) <= 58982 || (i32(HK_PLAYER_X) >= 6501900 && i32(HK_PLAYER_X) <= 8244429)) && abs(i32(HK_PLAYER_Y) - 353239) <= 19661 max 3 timeout 900
walk 103.39   # run-up
walk 103.82   # take-off
hold right+cross for 28
hold right for 29
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b1-h004-arc 120.140 5.390 99.76 125.25
loop mound-escape-b1-h004 until expr (abs(i32(HK_PLAYER_X) - 7873495) <= 58982 || (i32(HK_PLAYER_X) >= 6501403 && i32(HK_PLAYER_X) <= 8244429)) && abs(i32(HK_PLAYER_Y) - 353239) <= 19661 max 3 timeout 900
walk 111.28   # run-up
walk 111.71   # take-off
hold right+cross for 34
hold right for 27
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b1-h005-arc 126.780 9.390 99.75 125.25
loop mound-escape-b1-h005 until expr (abs(i32(HK_PLAYER_X) - 8308654) <= 58982 || (i32(HK_PLAYER_X) >= 8241922 && i32(HK_PLAYER_X) <= 8637645)) && abs(i32(HK_PLAYER_Y) - 615383) <= 19661 max 3 timeout 900
walk 119.71   # run-up
walk 120.14   # take-off
hold right+cross for 34
hold right for 14
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b1-h006-arc 129.140 14.350 126.31 131.25
loop mound-escape-b1-h006 until expr (abs(i32(HK_PLAYER_X) - 8463319) <= 58982 || (i32(HK_PLAYER_X) >= 8369392 && i32(HK_PLAYER_X) <= 8530051)) && abs(i32(HK_PLAYER_Y) - 940442) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 6501171 && i32(HK_PLAYER_X) <= 8244429 && abs(i32(HK_PLAYER_Y) - 353280) <= 19661   # mound-escape-b1-h006: back from the floor at y 5.39 (x 99.2 to 125.8)
walk 124.68   # run-up
walk 125.11   # take-off
hold right+cross for 20
hold right for 4
wait until HK_WALK_READY == 1 timeout 300
end
walk 126.78   # take-off
hold cross for 6
hold right+cross for 22
hold right for 4
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b1-h007-arc 134.670 18.390 128.26 129.61
loop mound-escape-b1-h007 until expr (abs(i32(HK_PLAYER_X) - 8825733) <= 58982 || (i32(HK_PLAYER_X) >= 8632091 && i32(HK_PLAYER_X) <= 9030861)) && abs(i32(HK_PLAYER_Y) - 1205207) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 8241693 && i32(HK_PLAYER_X) <= 8637645 && abs(i32(HK_PLAYER_Y) - 615424) <= 19661   # mound-escape-b1-h007: back from the floor at y 9.39 (x 125.8 to 131.8)
walk 127.19   # take-off
hold cross for 6
hold right+cross for 22
hold right for 4
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 6501171 && i32(HK_PLAYER_X) <= 8244429 && abs(i32(HK_PLAYER_Y) - 353280) <= 19661   # mound-escape-b1-h007: back from the floor at y 5.39 (x 99.2 to 125.8)
walk 124.46   # run-up
walk 124.89   # take-off
hold right+cross for 20
hold right for 4
wait until HK_WALK_READY == 1 timeout 300
walk 126.86   # take-off
hold cross for 6
hold right+cross for 22
hold right for 4
wait until HK_WALK_READY == 1 timeout 300
end
walk 129.41
walk 128.98   # run-up
walk 129.41   # take-off
hold right+cross for 24
hold right for 14
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-b1-h008-arc 138.680 20.390 132.27 137.25
loop mound-escape-b1-h008 until expr (abs(i32(HK_PLAYER_X) - 9088532) <= 58982 || (i32(HK_PLAYER_X) >= 9030865 && i32(HK_PLAYER_X) <= 9161933)) && abs(i32(HK_PLAYER_Y) - 1336279) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 8241728 && i32(HK_PLAYER_X) <= 8637645 && abs(i32(HK_PLAYER_Y) - 615424) <= 19661   # mound-escape-b1-h008: back from the floor at y 9.39 (x 125.8 to 131.8)
walk 131.06   # take-off
hold cross for 18
hold left+cross for 10
hold left for 4
wait until HK_WALK_READY == 1 timeout 300
walk 129.41
walk 128.98   # run-up
walk 129.41   # take-off
hold right+cross for 24
hold right for 14
wait until HK_WALK_READY == 1 timeout 300
walk 134.94
end
if expr i32(HK_PLAYER_X) >= 8372010 && i32(HK_PLAYER_X) <= 8532669 && abs(i32(HK_PLAYER_Y) - 940416) <= 19661   # mound-escape-b1-h008: back from the floor at y 14.35 (x 127.8 to 130.1)
walk 129.04
walk 128.61   # run-up
walk 129.04   # take-off
hold right+cross for 28
hold right for 15
wait until HK_WALK_READY == 1 timeout 300
end
walk 135.22
walk 134.79   # run-up
walk 135.22   # take-off
hold right+cross for 12
hold right for 13
wait until HK_WALK_READY == 1 timeout 300
end
wait 2
wait until HK_GAME_MODE == 1 timeout 1800
