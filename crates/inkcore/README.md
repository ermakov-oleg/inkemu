# inkcore

The core of [inkemu](https://github.com/ermakov-oleg/inkemu): the Xteink X4 Pro InkApp (XTOS Licorice) Lua host.
It runs an app's Lua 5.5 with 32-bit integers and floats, like the device, and implements the `ctx` API, drawing,
fonts, input, the lock screen and the device clock.

It is the engine of the `inkemu` binary, the `inkemu` Python package and the browser emulator; on its own it has no
stable API.
