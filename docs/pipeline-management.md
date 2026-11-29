# Pipeline management

A pipeline state object (PSO) is created by the title, not by us, and creating
one is expensive: translation plus driver compilation. Two caches keep that
cost off a frame.

## 1. Translated shaders

See [shader-management](shader-management.md). Keyed by content, translator
version and host settings; bounded on disk by
`VICTORY_SHADER_CACHE_MAX_MB`.

## 2. Host pipelines in the driver

Once a pipeline is created, the driver caches its compiled form on disk itself.
`victory warm` makes the pipelines earlier runs recorded, so the driver has
them before a run needs one:

```powershell
VICTORY_PIPELINE_BOOK=1 victory run <title.exe> --execute   # record the pipelines
victory warm --used                                         # make them ahead
```

Warming uses the recorded book (`victory-gpu/src/pipeline/known/`), so it can
be repeated after a translator or driver change without guessing.

## Reuse and validity

A pipeline is keyed by its full description — stages, root signature, render
target formats, sample count, shader bytecode. The tree does not invent
"compatible" pipelines: a miss creates, and the driver deduplicates identical
descriptions itself.

This is deliberate. A cached pipeline reused with the wrong formats is a
rendering bug that appears far from its cause; the audit's visual-regression
gate exists for exactly that class of mistake.

## Creation cost and stutter

Cold, the first frames of a scene compile pipelines; warm, they do not. The
target is that a player sees the warm path:

1. `victory shaders` translates ahead, once per translation key;
2. `victory warm` creates host pipelines, once per key or driver change;
3. play.

The launcher records which mode and engine were warmed last
(`<cache>\pipelines\warm-mode.txt`), so a changed mode or engine warms again and
an unchanged one does not.

## What is measured

Build and test timings are in [benchmarking](benchmarking.md). Pipeline
creation time in a title run is **not** measured here: no title run was
performed. `VICTORY_FRAMETIME_DUMP` includes `making` (pipelines being created)
and `cpu_prepare_ms` per interval, which is where a warm-vs-cold comparison
would be read from.
