KORORYTHM SKINLAB 0.1.8
=======================

SkinLab pulls Windows Media Player 12's look out of a Windows 7 volume
that you have mounted (a VHD/VMDK attached as a drive letter, a second
disk, a USB backup...). It only READS that volume; it never changes it.

QUICK START (the easy way)
--------------------------
1. Mount the Windows 7 volume so it has a drive letter (for example E:).
2. Open "Kororythm SkinLab" from the Start menu or the desktop.
3. Step 1 shows the volume it found. If the box is empty, type the drive
   letter (E:\) or press Browse... and pick the drive.
4. Press "Run every step" (bottom left) and wait. Each step gets a tick.
5. Press "Open the output folder". Results go to
   Documents\Kororythm SkinLab unless you picked another folder.

THE STEPS
---------
1. Find Windows Media Player   wmploc.dll, wmp.dll, language files, skins, registry
2. List what's inside          every image, layout and string in those files
3. Extract images and layouts  saves them as PNG / XML / text, and the
                               Windows 7 window frame (caption buttons, their
                               glows, the glass texture, your glass colour)
                               from aero.msstyles into extracted\aero
4. Sort and choose             groups them (orb, buttons, seek bar, glass...).
                               Click a thumbnail to leave it out of the pack.
5. Record the visualizations   loads Alchemy, Bars and Waves and the rest from
                               the volume, plays music into them and records
                               each preset to a .webm video plus a poster image.
                               Pick your own song here, or a test beat is used.
6. Study the visualizations    OPTIONAL. Needs Ghidra (ghidra-sre.org, Java 21).
                               Its folder (for example C:\ghidra) is found by
                               itself or picked in step 1; it is remembered.
                               Decompiles the visualization DLLs to C-like code
                               so their drawing math can be rewritten later.
7. Upscale                     2x and 4x with Real-ESRGAN (downloaded once,
                               about 45 MB). Falls back to plain resizing if
                               your graphics card can't run it.
8. Build the skin pack         wmp12-skin\ with skin.json for Kororythm
9. Report                      report.html: before/after, videos, warnings

You can run one step at a time ("Run step N"), go back to a step and run
it again, or "Run from here to the end". Stop halts after the current file.

COMMAND LINE
------------
  skinlab run --from E:\ [--out D:\wmp] [--step all|locate|extract|...]
              [--song C:\Music\song.flac] [--seconds 8] [--ghidra C:\ghidra]

TOOLS IT USES (downloaded or found automatically)
-------------------------------------------------
- ffmpeg: reuses the one Kororythm already downloaded
  (%APPDATA%\Kororythm\tools\ffmpeg.exe), otherwise downloads it once.
- Real-ESRGAN ncnn-vulkan for upscaling.
- Ghidra only for the optional step 6.

IF A VISUALIZATION ISN'T RECORDED
---------------------------------
Step 5 writes visualizations\lookup.txt: every registry entry it read, the
DLL each one points to and where it looked for it. Alchemy and Bars and
Waves are built into the player itself (wmp.dll), so they are tried there.

NOTE
----
The images and visualizations belong to Microsoft. The pack is for your
own personal use with Kororythm; don't redistribute it.
