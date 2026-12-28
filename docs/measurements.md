# Measurements

`media-center-measure` measures a finished build with 100,000 made-up titles in a temporary folder. It never opens
your library. Close other programs, leave the computer alone for about 25 minutes, and run this from the folder of the
build:

```sh
media-center-measure
```

The results go to `measurements.md` in the current folder, next to the targets NFR-1 to NFR-5 of the
[design document](design/Media-Center-Design.md). `--quick` takes about 5 minutes and shows only whether something is
badly wrong. `--compatibility` draws with OpenGL, to compare it with the usual way.

## Not measured on a TV PC yet

These results are from December 28, 2026, on a cloud computer without a graphics card (Ubuntu 24.04, 4 threads of a
Xeon at 2.1 GHz, 16 GiB). Its processor draws the pictures, so nothing here says how the TV app does on a real screen.
They come from `--quick`, which starts everything 5 times instead of 30.

| What | Measured | Target |
|---|---|---|
| A page of 50 titles while films are added, p95 | 18 ms | under 20 ms |
| Service ready, p95 | 22 ms | under 500 ms |
| First screen takes input, p95 | 656 ms | under 2,000 ms |
| Press to drawn frame, p95 | 36 ms | under 50 ms |
| Another theme, p95 | 139 ms | under 1,000 ms |
| Private memory of the service | 32 MiB | under 50 MiB |

These three need a graphics card. Here they missed their targets:

| What | Measured | Target |
|---|---|---|
| Time between frames, p50 | 27 ms | 99 % within one refresh |
| Private memory of the TV app | 476 MiB, with the pictures that a graphics card would hold | under 250 MiB |
| Processor use of both programs at rest | 4 % of one core | under 1 % |

With an empty library the TV app takes 250 MiB here, so on a real PC the first run will show whether the memory target
can be met. If it can't, compare the run with `--compatibility`.

## What the measurements changed

- The TV app shows the first 100 games and films at once and reads the rest behind that. It keeps the shelves in
  columns, and only makes what is on the screen.
- It draws only what changed. After ten seconds without the remote, and behind another program, it looks for news less
  often.
- The service adds 10 titles at a time, so that a page of the library never waits long.
- It lists a folder with films once for all of its pictures. Before, a folder with many films took minutes of
  processor time each day.

The time from the remote to the picture on the TV also includes the receiver and the TV. Only a high-speed camera
shows those.
