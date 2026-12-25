#!/bin/bash
# Renders every screen off-screen. Usage: shots.sh <folder with desk.png>
S="$1"; export CUT_DATA="$S/prof"; C=target/release/cut.exe
$C --dev view=work in=$S/desk.png area=300,220,561,300 out=$S/work.png >/dev/null
$C --dev view=overlay in=$S/desk.png "do=down 294 226;move 600 400;move 866 526;shot $S/o2.png" >/dev/null
$C --dev view=overlay in=$S/desk.png "do=move 960 40;wait 0.6" out=$S/o1.png >/dev/null
$C --dev view=overlay in=$S/desk.png "do=move 700 700;wait 0.6" out=$S/o3.png >/dev/null
$C --dev view=toast in=$S/desk.png area=300,220,561,300 out=$S/toast.png >/dev/null
$C --dev view=editor in=$S/desk.png area=300,220,561,300 size=1100x720 "do=click 550 200;down 800 480;move 700 420;move 620 380;up 620 380;key 82;down 300 180;move 500 260;up 500 260;key 78;click 760 220;click 800 300;key 84;click 640 520;type Total is wrong;click 300 668;type Total shows NaN after paying" out=$S/editor.png >/dev/null
$C --dev view=editor in=$S/desk.png area=300,220,561,300 size=1100x720 "do=key 67;down 1072 615;move 700 450;up 700 450" out=$S/crop.png >/dev/null
$C --dev view=snips "do=move 160 220;wait 0.5" out=$S/lib.png >/dev/null
$C --dev view=bugs out=$S/bugs.png >/dev/null
$C --dev view=settings out=$S/settings.png size=1160x1180 >/dev/null
