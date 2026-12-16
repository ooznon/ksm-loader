title=Test Song V2
artist=Test Artist 2
effect=Custom Effector
illustrator=Someone
m=test2.ogg
level=8
difficulty=1
t=150
bpm=150
offset=1.500
beat=5
version=2.00
mvol=1.0
filter_type=peak
fx-l=dest
fx-r[0]=switchaudio;index=1

#define_filter=custom_lpf
type=lpf
freq=500
q=1.2
-

#define_fx=my_retrigger
type=retrigger
updatePeriod=1/8
mix=0.4
gate=0.6
-

#define_camera=cam_test
zoom_bottom
0;0.5
30;1.2;s=1
60;0.5
slam_shake=3
-

(1/4)
0000 | 00 00 00 00
filter_type=my_retrigger
0000 | 1A 00 00 00
tilt=top
0000 | 00 00 0o 00
zoom_bottom=0.5
0000 | 00 00 00 00
tilt=zero
0000 | 00 00 00 00
line=5
0000 | 00 00 00 00
split=63
0000 | 00 00 00 00
line=5

t=100
(1/4)
0000 | 02 00 - 00
stop=60
0000 | 00 00 - 00
