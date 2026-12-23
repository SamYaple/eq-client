# The client's icon

`eq-client.svg` is the icon, and `eq-client-small.svg` is its plainer drawing
for 24 pixels and below. Both are original artwork for this project. The sword
and its hilt hint at a T over the M.

After changing either, run `make.py` and commit the files it writes. Windows
gets `apps/eq-client/icon.ico`, inside the program. Linux gets
`crates/eq-client-render/src/window_icon.png` for its window, and the AppImage
takes `eq-client.svg` itself.
