at 99.00 31.39
clear mound-escape-c-h001-arc 105.500 31.390 98.75 114.68
loop mound-escape-c-h001 until expr (abs(i32(HK_PLAYER_X) - 6914048) <= 58982 || (i32(HK_PLAYER_X) >= 6435635 && i32(HK_PLAYER_X) <= 7551875)) && abs(i32(HK_PLAYER_Y) - 2057175) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 1598464) <= 19661   # mound-escape-c-h001: back from the floor at y 24.39 (x 93.2 to 117.8)
walk 115.61
walk 115.61   # take-off
hold cross for 6
hold right+cross for 10
hold right for 13
wait until HK_WALK_READY == 1 timeout 300
walk 118.24
walk 118.67   # run-up
walk 118.24   # take-off
hold left+cross for 34
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 111.32
walk 111.75   # run-up
walk 111.32   # take-off
hold left+cross for 16
hold left for 23
wait until HK_WALK_READY == 1 timeout 300
walk 106.35   # run-up
walk 105.92   # take-off
hold left+cross for 16
hold left for 23
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 7714833 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h001: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 118.61   # run-up
walk 118.18   # take-off
hold left+cross for 34
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 110.44
walk 110.87   # run-up
walk 110.44   # take-off
hold left+cross for 16
hold left for 23
wait until HK_WALK_READY == 1 timeout 300
walk 105.47   # run-up
walk 105.04   # take-off
hold left+cross for 12
hold left for 22
wait until HK_WALK_READY == 1 timeout 300
end
walk 100.11
walk 99.68   # run-up
walk 100.11   # take-off
hold right+cross for 16
hold right for 23
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h002-arc 110.200 31.390 98.75 114.68
loop mound-escape-c-h002 until expr (abs(i32(HK_PLAYER_X) - 7222067) <= 58982 || (i32(HK_PLAYER_X) >= 6435635 && i32(HK_PLAYER_X) <= 7551684)) && abs(i32(HK_PLAYER_Y) - 2057175) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 1598464) <= 19661   # mound-escape-c-h002: back from the floor at y 24.39 (x 93.2 to 117.8)
walk 115.61
walk 115.61   # take-off
hold cross for 6
hold right+cross for 10
hold right for 13
wait until HK_WALK_READY == 1 timeout 300
walk 118.23
walk 118.66   # run-up
walk 118.23   # take-off
hold left+cross for 34
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 111.32
walk 111.75   # run-up
walk 111.32   # take-off
hold left+cross for 16
hold left for 23
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 7714800 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h002: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 118.61   # run-up
walk 118.18   # take-off
hold left+cross for 34
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 111.27
walk 111.70   # run-up
walk 111.27   # take-off
hold left+cross for 16
hold left for 23
wait until HK_WALK_READY == 1 timeout 300
end
walk 105.07   # run-up
walk 105.50   # take-off
hold right+cross for 12
hold right for 22
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h003-arc 115.740 24.390 98.75 114.68
loop mound-escape-c-h003 until expr (abs(i32(HK_PLAYER_X) - 7585137) <= 58982 || (i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141)) && abs(i32(HK_PLAYER_Y) - 1598423) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 7714805 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h003: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 118.61   # run-up
walk 118.18   # take-off
hold left+cross for 34
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 110.44
end
walk 109.77   # run-up
walk 110.20   # take-off
hold right+cross for 16
hold right for 24
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h004-arc 112.140 24.390 93.75 117.25
loop mound-escape-c-h004 until expr (abs(i32(HK_PLAYER_X) - 7349207) <= 58982 || (i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141)) && abs(i32(HK_PLAYER_Y) - 1598423) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 7718074 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h004: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 119.77   # run-up
walk 119.34   # take-off
hold left+cross for 5
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
end
walk 116.17   # run-up
walk 115.74   # take-off
hold left+cross for 8
hold left for 18
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h005-arc 107.580 24.390 93.75 117.25
loop mound-escape-c-h005 until expr (abs(i32(HK_PLAYER_X) - 7050363) <= 58982 || (i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141)) && abs(i32(HK_PLAYER_Y) - 1598423) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 7718074 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h005: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 119.06
walk 119.49   # run-up
walk 119.06   # take-off
hold left+cross for 8
hold left for 28
wait until HK_WALK_READY == 1 timeout 300
walk 112.15
end
walk 111.86
walk 112.29   # run-up
walk 111.86   # take-off
hold left+cross for 12
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h006-arc 102.730 24.390 93.75 117.25
loop mound-escape-c-h006 until expr (abs(i32(HK_PLAYER_X) - 6732513) <= 58982 || (i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141)) && abs(i32(HK_PLAYER_Y) - 1598423) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 7718074 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h006: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 119.06
walk 119.49   # run-up
walk 119.06   # take-off
hold left+cross for 8
hold left for 28
wait until HK_WALK_READY == 1 timeout 300
walk 112.70
walk 113.13   # run-up
walk 112.70   # take-off
hold left+cross for 12
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
walk 108.84   # run-up
walk 108.41   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
end
walk 105.36
walk 105.79   # run-up
walk 105.36   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h007-arc 100.110 24.390 93.75 117.25
loop mound-escape-c-h007 until expr (abs(i32(HK_PLAYER_X) - 6560809) <= 58982 || (i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141)) && abs(i32(HK_PLAYER_Y) - 1598423) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 7718074 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h007: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 119.06
walk 119.49   # run-up
walk 119.06   # take-off
hold left+cross for 8
hold left for 28
wait until HK_WALK_READY == 1 timeout 300
walk 112.70
walk 113.13   # run-up
walk 112.70   # take-off
hold left+cross for 12
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
walk 108.84   # run-up
walk 108.41   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 106.21   # run-up
walk 105.78   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
end
walk 103.16   # run-up
walk 102.73   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h008-arc 95.820 24.390 93.75 117.25
loop mound-escape-c-h008 until expr (abs(i32(HK_PLAYER_X) - 6279660) <= 58982 || (i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141)) && abs(i32(HK_PLAYER_Y) - 1598423) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 5951271 && i32(HK_PLAYER_X) <= 6111930 && abs(i32(HK_PLAYER_Y) - 1664000) <= 19661   # mound-escape-c-h008: back from the floor at y 25.39 (x 90.9 to 93.2)
drop 94.87 24.39
walk 95.42
walk 94.99   # run-up
walk 95.42   # take-off
hold right+cross for 12
hold right for 19
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 7718074 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h008: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 119.06
walk 119.49   # run-up
walk 119.06   # take-off
hold left+cross for 8
hold left for 28
wait until HK_WALK_READY == 1 timeout 300
walk 112.70
walk 113.13   # run-up
walk 112.70   # take-off
hold left+cross for 12
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
walk 108.84   # run-up
walk 108.41   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 106.21   # run-up
walk 105.78   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 103.59   # run-up
walk 103.16   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
end
walk 100.54   # run-up
walk 100.11   # take-off
hold left+cross for 12
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h009-arc 92.080 25.390 93.75 117.25
loop mound-escape-c-h009 until expr (abs(i32(HK_PLAYER_X) - 6034555) <= 58982 || (i32(HK_PLAYER_X) >= 5949693 && i32(HK_PLAYER_X) <= 6110352)) && abs(i32(HK_PLAYER_Y) - 1663959) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 7718074 && i32(HK_PLAYER_X) <= 7916749 && abs(i32(HK_PLAYER_Y) - 1795072) <= 19661   # mound-escape-c-h009: back from the floor at y 27.39 (x 117.8 to 120.8)
walk 119.06
walk 119.49   # run-up
walk 119.06   # take-off
hold left+cross for 8
hold left for 28
wait until HK_WALK_READY == 1 timeout 300
walk 111.87
walk 112.30   # run-up
walk 111.87   # take-off
hold left+cross for 12
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
walk 106.75
walk 107.18   # run-up
walk 106.75   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 102.74
walk 103.17   # run-up
walk 102.74   # take-off
hold left+cross for 5
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 99.84
walk 100.27   # run-up
walk 99.84   # take-off
hold left+cross for 8
hold left for 18
wait until HK_WALK_READY == 1 timeout 300
end
walk 96.25   # run-up
walk 95.82   # take-off
hold left+cross for 12
hold left for 15
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h010-arc 87.100 29.630 91.34 92.69
loop mound-escape-c-h010 until expr (abs(i32(HK_PLAYER_X) - 5708186) <= 58982 || (i32(HK_PLAYER_X) >= 5632389 && i32(HK_PLAYER_X) <= 5783983)) && abs(i32(HK_PLAYER_Y) - 1941832) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 1598464) <= 19661   # mound-escape-c-h010: back from the floor at y 24.39 (x 93.2 to 117.8)
walk 93.56
walk 93.56   # take-off
hold cross for 6
hold left+cross for 2
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
end
walk 92.51   # run-up
walk 92.08   # take-off
hold left+cross for 24
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h011-arc 79.910 32.440 86.49 87.71
loop mound-escape-c-h011 until expr (abs(i32(HK_PLAYER_X) - 5236982) <= 58982 || (i32(HK_PLAYER_X) >= 5170250 && i32(HK_PLAYER_X) <= 5321844)) && abs(i32(HK_PLAYER_Y) - 2125988) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 1598464) <= 19661   # mound-escape-c-h011: back from the floor at y 24.39 (x 93.2 to 117.8)
walk 94.25   # take-off
hold cross for 6
hold left+cross for 2
hold left for 13
wait until HK_WALK_READY == 1 timeout 300
walk 92.61   # run-up
walk 92.18   # take-off
hold left+cross for 24
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
end
walk 87.53   # run-up
walk 87.10   # take-off
hold left+cross for 34
hold left for 18
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h012-arc 84.610 37.650 79.44 80.65
loop mound-escape-c-h012 until expr (abs(i32(HK_PLAYER_X) - 5545001) <= 58982 || (i32(HK_PLAYER_X) >= 5451074 && i32(HK_PLAYER_X) <= 5657058)) && abs(i32(HK_PLAYER_Y) - 2467430) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 5629874 && i32(HK_PLAYER_X) <= 5790533 && abs(i32(HK_PLAYER_Y) - 1941806) <= 19661   # mound-escape-c-h012: back from the floor at y 29.63 (x 86.0 to 88.3)
walk 87.91   # run-up
walk 87.48   # take-off
hold left+cross for 34
hold left for 18
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 1598464) <= 19661   # mound-escape-c-h012: back from the floor at y 24.39 (x 93.2 to 117.8)
walk 94.25   # take-off
hold cross for 6
hold left+cross for 2
hold left for 13
wait until HK_WALK_READY == 1 timeout 300
walk 92.61   # run-up
walk 92.18   # take-off
hold left+cross for 24
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
walk 86.92
walk 87.35   # run-up
walk 86.92   # take-off
hold left+cross for 28
hold left for 20
wait until HK_WALK_READY == 1 timeout 300
end
walk 79.91   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h013-arc 88.350 40.940 83.73 85.77
loop mound-escape-c-h013 until expr (abs(i32(HK_PLAYER_X) - 5790106) <= 58982 || (i32(HK_PLAYER_X) >= 5732439 && i32(HK_PLAYER_X) <= 5856838)) && abs(i32(HK_PLAYER_Y) - 2683044) <= 19661 max 6 timeout 1800
if expr i32(HK_PLAYER_X) >= 5173209 && i32(HK_PLAYER_X) <= 5324803 && abs(i32(HK_PLAYER_Y) - 2126105) <= 19661   # mound-escape-c-h013: back from the floor at y 32.44 (x 79.0 to 81.2)
walk 80.23   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 5629880 && i32(HK_PLAYER_X) <= 5790539 && abs(i32(HK_PLAYER_Y) - 1941806) <= 19661   # mound-escape-c-h013: back from the floor at y 29.63 (x 86.0 to 88.3)
walk 86.23
walk 86.66   # run-up
walk 86.23   # take-off
hold left+cross for 24
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
walk 80.28   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 5948686 && i32(HK_PLAYER_X) <= 6109345 && abs(i32(HK_PLAYER_Y) - 1664000) <= 19661   # mound-escape-c-h013: back from the floor at y 25.39 (x 90.8 to 93.2)
walk 92.06
walk 92.06   # take-off
hold cross for 6
hold left+cross for 22
hold left for 14
wait until HK_WALK_READY == 1 timeout 300
walk 86.26
walk 86.69   # run-up
walk 86.26   # take-off
hold left+cross for 24
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
walk 80.31   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 1598464) <= 19661   # mound-escape-c-h013: back from the floor at y 24.39 (x 93.2 to 117.8)
walk 94.25   # take-off
hold cross for 6
hold left+cross for 2
hold left for 13
wait until HK_WALK_READY == 1 timeout 300
walk 92.61   # run-up
walk 92.18   # take-off
hold left+cross for 24
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
walk 86.92
walk 87.35   # run-up
walk 86.92   # take-off
hold left+cross for 28
hold left for 20
wait until HK_WALK_READY == 1 timeout 300
walk 80.28   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
end
clear mound-escape-c-h013-tight 88.350 40.940 83.73 85.77
heal
walk 84.18   # run-up
walk 84.61   # take-off
hold right+cross for 16
hold right for 11
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h014-arc 80.880 43.380 88.02 88.82
loop mound-escape-c-h014 until expr (abs(i32(HK_PLAYER_X) - 5300552) <= 58982 || (i32(HK_PLAYER_X) >= 5215690 && i32(HK_PLAYER_X) <= 5403544)) && abs(i32(HK_PLAYER_Y) - 2842952) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 5632108 && i32(HK_PLAYER_X) <= 5783702 && abs(i32(HK_PLAYER_Y) - 1941806) <= 19661   # mound-escape-c-h014: back from the floor at y 29.63 (x 86.0 to 88.2)
walk 86.27
walk 86.70   # run-up
walk 86.27   # take-off
hold left+cross for 24
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
walk 80.32   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
walk 84.59   # run-up
walk 85.02   # take-off
hold right+cross for 16
hold right for 8
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 5445115 && i32(HK_PLAYER_X) <= 5651099 && abs(i32(HK_PLAYER_Y) - 2467185) <= 19661   # mound-escape-c-h014: back from the floor at y 37.65 (x 83.1 to 86.2)
walk 84.80
walk 84.37   # run-up
walk 84.80   # take-off
hold right+cross for 16
hold right for 11
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 5947111 && i32(HK_PLAYER_X) <= 6107770 && abs(i32(HK_PLAYER_Y) - 1664000) <= 19661   # mound-escape-c-h014: back from the floor at y 25.39 (x 90.8 to 93.1)
walk 92.75   # run-up
walk 92.32   # take-off
hold left+cross for 24
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
walk 86.23
walk 86.66   # run-up
walk 86.23   # take-off
hold left+cross for 24
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
walk 80.56
walk 80.56   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
walk 85.54
walk 85.54   # take-off
hold cross for 6
hold right+cross for 10
hold right for 11
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 1598464) <= 19661   # mound-escape-c-h014: back from the floor at y 24.39 (x 93.2 to 117.8)
walk 94.25   # take-off
hold cross for 6
hold left+cross for 2
hold left for 13
wait until HK_WALK_READY == 1 timeout 300
walk 92.61   # run-up
walk 92.18   # take-off
hold left+cross for 24
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
walk 87.63   # run-up
walk 87.20   # take-off
hold left+cross for 34
hold left for 18
wait until HK_WALK_READY == 1 timeout 300
walk 80.00   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
walk 84.28   # run-up
walk 84.71   # take-off
hold right+cross for 16
hold right for 11
wait until HK_WALK_READY == 1 timeout 300
end
walk 88.78   # run-up
walk 88.35   # take-off
hold left+cross for 34
hold left for 20
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h015-arc 73.270 42.390 80.14 81.90
loop mound-escape-c-h015 until expr (abs(i32(HK_PLAYER_X) - 4801823) <= 58982 || (i32(HK_PLAYER_X) >= 3982696 && i32(HK_PLAYER_X) <= 4932010)) && abs(i32(HK_PLAYER_Y) - 2778071) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 5448558 && i32(HK_PLAYER_X) <= 5654542 && abs(i32(HK_PLAYER_Y) - 2467185) <= 19661   # mound-escape-c-h015: back from the floor at y 37.65 (x 83.2 to 86.2)
walk 84.71
walk 84.28   # run-up
walk 84.71   # take-off
hold right+cross for 16
hold right for 11
wait until HK_WALK_READY == 1 timeout 300
walk 88.17
walk 88.60   # run-up
walk 88.17   # take-off
hold left+cross for 28
hold left for 22
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 5173187 && i32(HK_PLAYER_X) <= 5324781 && abs(i32(HK_PLAYER_Y) - 2126105) <= 19661   # mound-escape-c-h015: back from the floor at y 32.44 (x 79.0 to 81.2)
walk 79.68
walk 79.39   # run-up
walk 79.68   # take-off
hold right+cross for 34
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
walk 84.78   # run-up
walk 85.21   # take-off
hold right+cross for 16
hold right for 8
wait until HK_WALK_READY == 1 timeout 300
walk 88.25
walk 88.68   # run-up
walk 88.25   # take-off
hold left+cross for 28
hold left for 22
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 6107955 && i32(HK_PLAYER_X) <= 7720141 && abs(i32(HK_PLAYER_Y) - 1598464) <= 19661   # mound-escape-c-h015: back from the floor at y 24.39 (x 93.2 to 117.8)
walk 94.25   # take-off
hold cross for 6
hold left+cross for 2
hold left for 13
wait until HK_WALK_READY == 1 timeout 300
walk 92.61   # run-up
walk 92.18   # take-off
hold left+cross for 24
hold left for 12
wait until HK_WALK_READY == 1 timeout 300
walk 87.63   # run-up
walk 87.20   # take-off
hold left+cross for 34
hold left for 18
wait until HK_WALK_READY == 1 timeout 300
walk 80.00   # take-off
hold cross for 6
hold right+cross for 28
hold right for 6
wait until HK_WALK_READY == 1 timeout 300
walk 84.28   # run-up
walk 84.71   # take-off
hold right+cross for 16
hold right for 11
wait until HK_WALK_READY == 1 timeout 300
walk 88.16
walk 88.59   # run-up
walk 88.16   # take-off
hold left+cross for 28
hold left for 22
wait until HK_WALK_READY == 1 timeout 300
end
walk 81.31   # run-up
walk 80.88   # take-off
hold left+cross for 24
hold left for 31
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h016-arc 67.600 42.390 61.32 74.71
loop mound-escape-c-h016 until expr (abs(i32(HK_PLAYER_X) - 4430234) <= 58982 || (i32(HK_PLAYER_X) >= 3982772 && i32(HK_PLAYER_X) <= 4932086)) && abs(i32(HK_PLAYER_Y) - 2778071) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 3333006 && i32(HK_PLAYER_X) <= 4246733 && abs(i32(HK_PLAYER_Y) - 2253824) <= 19661   # mound-escape-c-h016: back from the floor at y 34.39 (x 50.9 to 64.8)
walk 60.12   # take-off
hold cross for 14
hold left+cross for 10
hold left for 8
wait until HK_WALK_READY == 1 timeout 300
walk 57.91
walk 57.48   # run-up
walk 57.91   # take-off
hold right+cross for 28
hold right for 19
wait until HK_WALK_READY == 1 timeout 300
walk 63.98   # run-up
walk 64.41   # take-off
hold right+cross for 34
hold right for 27
wait until HK_WALK_READY == 1 timeout 300
end
if expr i32(HK_PLAYER_X) >= 3686504 && i32(HK_PLAYER_X) <= 3847163 && abs(i32(HK_PLAYER_Y) - 2566364) <= 19661   # mound-escape-c-h016: back from the floor at y 39.16 (x 56.3 to 58.7)
walk 58.38
walk 57.95   # run-up
walk 58.38   # take-off
hold right+cross for 24
hold right for 18
wait until HK_WALK_READY == 1 timeout 300
walk 64.46
walk 64.03   # run-up
walk 64.46   # take-off
hold right+cross for 34
hold right for 27
wait until HK_WALK_READY == 1 timeout 300
end
walk 73.70   # run-up
walk 73.27   # take-off
hold left+cross for 16
hold left for 25
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h017-arc 60.410 34.390 61.32 74.71
loop mound-escape-c-h017 until expr (abs(i32(HK_PLAYER_X) - 3959030) <= 58982 || (i32(HK_PLAYER_X) >= 3333006 && i32(HK_PLAYER_X) <= 4246733)) && abs(i32(HK_PLAYER_Y) - 2253783) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 3686514 && i32(HK_PLAYER_X) <= 3847173 && abs(i32(HK_PLAYER_Y) - 2566364) <= 19661   # mound-escape-c-h017: back from the floor at y 39.16 (x 56.3 to 58.7)
walk 57.39   # run-up
walk 57.82   # take-off
hold right+cross for 24
hold right for 18
wait until HK_WALK_READY == 1 timeout 300
walk 63.20   # run-up
walk 63.63   # take-off
hold right+cross for 8
hold right for 18
wait until HK_WALK_READY == 1 timeout 300
end
walk 68.03   # run-up
walk 67.60   # take-off
hold left+cross for 24
hold left for 28
wait until HK_WALK_READY == 1 timeout 300
end
fight 3
clear mound-escape-c-h018-arc 68.430 33.660 51.41 64.25
loop mound-escape-c-h018 until expr (abs(i32(HK_PLAYER_X) - 4484628) <= 58982 || (i32(HK_PLAYER_X) >= 4404019 && i32(HK_PLAYER_X) <= 4705465)) && abs(i32(HK_PLAYER_Y) - 2205942) <= 19661 max 3 timeout 900
if expr i32(HK_PLAYER_X) >= 4245213 && i32(HK_PLAYER_X) <= 4405872 && abs(i32(HK_PLAYER_Y) - 2319360) <= 19661   # mound-escape-c-h018: back from the floor at y 35.39 (x 64.8 to 67.2)
walk 66.62   # take-off
hold left+cross for 5
hold left for 19
wait until HK_WALK_READY == 1 timeout 300
end
walk 63.45
walk 63.02   # run-up
walk 63.45   # take-off
hold right+cross for 12
hold right for 24
wait until HK_WALK_READY == 1 timeout 300
end
wait 2
wait until HK_GAME_MODE == 1 timeout 1800
