# Asset preview implementation

## Current support

Select a file in Changes or History. Both pages use the same embedded viewer. The table describes implemented behavior. The detailed checklist below also lists requested features that are still missing. A blank or unchecked item is not a claim of support.

| Format | Preview | Metadata | Comparison | Playback | Dependencies | Requirements |
|---|---|---|---|---|---|---|
| PNG, JPEG, BMP, ICO, TIFF, TGA, QOI, PNM | Still | Recognized dimensions | Split, single, wipe, overlay, blink, difference | No | None | First decoded image |
| Radiance HDR, EXR, DDS | RGBA8 still | Recognized dimensions | Still modes | No | None | Supported DXT subset. HDR and EXR use exposure and Reinhard or clipping |
| SVG, SVGZ | Rasterized shapes | Canvas | Still modes, patch | No | No external files | 2 MiB decompressed, no text, embedded images or DTDs |
| GIF, WebP, APNG | Still and frames | Duration, frame hashes | Shared time, still modes | Play, pause, step, speed, seek, repeat | None | Animation limits below |
| ASE, Aseprite | Composited frames | Tag direction, frame ranges, layer order, visibility, blend and opacity | Playback and properties | Shared time | Internal cels | Layer isolation by index, tag ranges by name. Bounded subset, no tilesets, unsupported chunks rejected |
| KRA, ORA | Saved composite, ORA layer isolation | ZIP entries and layer properties | Still modes | No | mergedimage.png | Stored or deflated, 16 MiB, CRC checked |
| GLB, glTF 2.0 | Static scene, base colors and wireframe | JSON fields, mesh counts | Linked orbit, pan, zoom, presets | No | First BIN chunk, base64 data URI or external buffer up to 8 MiB | Float VEC3 triangles, default scene transforms, mesh space if scenes absent, selected float UVs and base color maps, no compression or skinning |
| OBJ | Flat shading, wireframe or vertices | Vertex and triangle counts | Linked cameras | No | Relative mtllib and texture references | Positive and relative indices, fan triangulation, diffuse colors and map_Kd |
| MTL | Diffuse swatches and selectable preview meshes | Selected material fields | Tag and line | No | Selected texture references | Diffuse approximation without shader execution |
| STL, PLY | Mesh, vertices | Displayed triangles | Linked cameras | No | None | Binary or ASCII STL, ASCII PLY with XYZ first |
| XYZ, MagicaVoxel VOX | Points | File fields, first voxel model dimensions and count | Linked cameras | No | None | XYZ text, first XYZI chunk, selected palette and up to 3000 voxel properties, slices of up to 65536 voxels |
| 3MF | Triangle mesh | Units | Linked cameras | No | Standard 3D/3dmodel.model | No component transforms or materials |
| DXF | Line drawing | Segment count | Linked cameras | No | None | ASCII LINE records |
| G-code, GCO | Linear toolpaths with travel toggle | Layer hashes, tool changes and positive extrusion on displayed moves | Linked cameras | No | None | Up to 12000 moves, whitespace-separated uppercase commands, no arcs or printer simulation |
| KiCad PCB, schematic, symbol, footprint | Tracks, lines and simple schematic wires | Selected declaration lines | Geometry and line properties | No | None | Text heuristics, no transforms, symbol layout or connectivity analysis |
| GIMP GPL, text PAL, RGB HEX, ACT, ASEF | Swatches | Palette rows | By line | No | None | Up to 512 colors |
| AIFF, AIF | Waveform, spectrogram and optional playback | Rate, depth, silence, peak, RMS | PCM comparison | Optional audio | No external tools | Uncompressed integer PCM, 8/16/24/32 bit, integral sample rates to 384 kHz, up to 32 channels |
| Sprite sheets and image sequences | Row-major grid or consecutive numbered siblings | Frame timing | Shared controls | Silent | Local siblings in original revision | Sheets up to 1600 pixels per edge and 240 frames, sequences up to 32 matching PNG, JPEG, BMP or WebP files |
| JSON sprite atlas | Named regions and playback | Coordinates, duration and pixel hashes | By name in properties, by position in player | Silent | Relative meta.image path | Unrotated frames in array or object form, up to 240 regions, 8 MiB image and 1600 pixels per edge |
| WAV | Peaks and spectrogram | Rate, channels, duration | Normalized time, peak overlay and absolute peak difference | Optional audio | None | 8/16/24/32-bit PCM or 32/64-bit float converted to 16-bit for analysis, first channel for spectrum |
| MP3, FLAC, Ogg Vorbis | Optional player, waveform and spectrogram | Rate, channels, peak and RMS | Choose Before or After | Play, pause, volume, seek when supported | Device for playback | audio-output feature, analysis of first 4194304 decoded samples |
| AVI Motion JPEG | JPEG frames | Main-header timing and decoded frame hashes | Shared time | Silent | None | First RIFF, ungrouped stream 00dc or 00db with complete JPEG frames |
| PDF | CPU-rendered pages | Page count | Shared page number and still modes | No | Embedded fonts | pdf-preview feature, no fallback fonts or CMaps |
| DOCX, PPTX, ODT, ODP | Paragraph text and selected speaker notes | Package entries | Paragraph position | No | Internal XML | Standard paths, at most 16 PPTX slides, no layout or macros |
| XLSX | Selectable sparse cell tables and formulas | Package entries | Sheet number and address | No | Shared strings | Up to 16 numbered worksheets, no formula evaluation |
| Markdown, AsciiDoc, LaTeX source | Static line formatting | Headings | Side by side, line properties | No | None | Basic heading, quote and fenced-code recognition |
| Jupyter IPYNB | Cell source, basic Markdown and plain output | JSON paths | By cell index and position of stable cell IDs | No | None | No execution, HTML or interactive outputs |
| JSON, ARB, HAR, YAML | Flattened values and optional JSON tree | Escaped paths | By key, arrays by index | No | None | Strict JSON, YAML values representable as JSON |
| GeoJSON | Local geometry sketch | Coordinate range | Fitted maps and JSON paths | No | No tiles | Longitude/latitude, up to 20000 coordinates, no projection correction |
| Tiled TMJ, JSON maps, TMX CSV, TSX metadata, LDtk | Tile ID colors | JSON paths | By position | No | Short URI references | Selectable numeric Tiled layers or first level IntGrid, no tileset art |
| XML, XAML, XLIFF, XLF, RESX, TMX, UI, KML, GPX, MusicXML, XSD, CSPROJ, NUSPEC | Element and attribute paths | Text nodes | Positional | No | No external entities | UTF-8, no DTD, no format-specific rendering |
| TOML | Section-aware fields | Keys, arrays of tables | By path | No | None | No dependency resolution |
| INI, CFG, FTL, properties, CSS, QML, TSCN, TRES, Unity text, META, prefab, MAT | Assignment rows | Selected groups and Unity or Godot scene hierarchies | By property | No | None | Line heuristic, later duplicates can replace values |
| GLSL, vertex, fragment, HLSL, WGSL, shader, gdshader | Selected declarations | Names and locations | By line | No | Include text only | No compilation |
| Protobuf source | Messages and field declarations | Numbers | By scope and number | No | None | Simple single-line declarations |
| LOG, JSONL, NDJSON | Event lines | Counts by level | By line | No | None | First 2048 events, sampled counts |
| SRT, VTT | Timing and cue text | Cue positions | By line and timestamp | No | None | Line heuristic |
| CSV, TSV | Sortable tables | Header, row count, numeric statistics | Selectable unique column or row number, columns by position | No | None | Header required, 256 columns, 32000 cells before property cap |
| ZIP, JAR, APK, NuGet, VSIX | Directory, selected UTF-8 manifest lines | Size, compression, encryption flag, declared CRC | By entry name | No | None | Standard central directory, no ZIP64 or binary Android XML |
| TAR, TGZ, TAR.GZ, GZ | Entry names or text excerpt | Sizes, types, SHA-256 | By entry name | No | None | Basic ustar, under 2048 entries, first gzip member up to 8 MiB, no extended path handling |
| PO, POT, MO, XLIFF, RESX, ARB, Android strings.xml, Apple .strings | Translation rows | Completion and duplicate keys | By key or source text, basic placeholder warnings | No | None | UTF-8, up to 2000 translations, limited escapes and plurals |
| EXE, DLL, ELF, SO, Mach-O, dylib | Header properties | Architecture and selected counts, PE section sizes and certificate table presence | By field | No | None | No signature verification, no universal or big-endian Mach-O |
| TTF, OTF, TTC, WOFF1 | Editable outline specimen and glyph grid | Glyph count, metrics, sampled outline hashes | By character | No | No font installation | First-face metadata, selectable specimen face, sampled outlines without shaping |
| SQLite | Schema and sampled row values | Header, versions | By name and rowid | No | No SQL connection | UTF-8 rowid tables with interior and leaf pages, up to 128 schema entries and 100 rows per table, no overflow or WAL |
| NPY | Indexed scatter plot and slice heatmap | Header, sample range, mean, nonfinite count and histogram | Fitted plots | No | None | Little-endian float32 or float64, first 8192 samples for statistics, slices show up to 64 × 64 values in C-order arrays of rank 1 to 3 |
| Safetensors | Tensor properties | Shape, dtype, hash | By tensor name | No | No model execution | 1 MiB header, up to 2048 entries |
| Mermaid MMD, DOT, GV, PlantUML | Graph layout | Node labels, connections | By identifier and edge | No | None | Simple arrow chains and bracket labels, no scripting or native layout engines |
| Draw.io, Excalidraw | Graph layout | Nodes, links, Excalidraw positions | By identifier and edge | No | None | Uncompressed mxCell XML or JSON elements with bound arrows, no original canvas fidelity |
| PSD, PSB | Flattened composite | Dimensions | Still modes | No | None | RGB or gray, 8 or 16 bit raw or PackBits, 16 MP, first extra channel used as alpha |
| ICNS, KTX, KTX2 | Largest embedded PNG or base mip | Dimensions | Still modes | No | None | Uncompressed RGB(A) or BGRA, KTX2 needs four channels |
| GPX, KML, SHP | Tracks or XY sketches | Sample counts | Linked cameras | No | None | Points, polylines and polygons without projection |
| LAS, PCD | Sampled cloud | Point fields | Linked cameras | No | None | Uncompressed LAS or ASCII PCD, 8192 samples |
| STEP, STP, IGES, IGS | Points and lines | Sample counts | Linked cameras | No | None | Cartesian points and polylines or IGES type 110 only |
| GBR, GTL, GBL, DRL | Centerlines, flashes or drill hits | Sample counts | Linked cameras | No | None | Gerber FSLAX subset and decimal drills. Unsuitable for manufacturing verification |
| ONNX | Up to 256 graph nodes, initializer dimensions and counts | Tensor types | Named fields | No | None | Bounded protobuf scan, no execution or external data |
| NPZ | First supported NPY plot | Member summary | Sample fields | No | None | Up to 16 members and 8 MiB |
| OpenAPI, Swagger, GraphQL SDL, AVSC, JSON Schema | Declaration fields | Selected requirements | Removal warnings | No | None | Shallow extraction without reference resolution |
| Cargo manifests and locks, package.json, Poetry lock, Yarn v1, requirements.txt, go.mod | Dependencies | Versions | Basic numeric version changes | No | None | No dependency resolution |
| PEM, CRT, CER, DER | X.509 identity, validity, serial, alternative names | SHA-256 | Fields | No | None | First certificate only, no chain or signature verification |
| LOG, JSONL, NDJSON, HAR | Rows | Event fields | Table | No | None | HAR strips queries and user info in parsed rows only. Raw files and patches can contain secrets |
| SRT, VTT, SSA, ASS | Cues | Timing and overlaps | Rows | No | None | Simple timestamps |
| HTML | Static text and headings | Text fields | Text | No | None | No browser, scripts or styles |
| MID, MIDI | Piano roll and note events | Track, tempo and meter fields | Rows | No | None | Up to 200000 events and 4096 completed notes |
| MP4, MOV, M4V, M4A | Motion JPEG frames and container properties | Track timing and bitrate | Fields and frame hashes | Silent video or optional audio | None | Single MJPEG description with standard sample tables, up to 240 frames. Rotation and edit lists are not applied |
| ODS | Named sheet grids | Stored values and formulas | Row and column | No | content.xml | At most 16 sheets, 4096 rows per sheet, 256 columns and 32000 sampled cells overall. Standard namespace prefixes only |
| SQL | Table reference diagram | Columns, constraints and indexes | By declaration name | No | None | Simple CREATE statements only. Quoted delimiters, comments and dialect extensions may not parse correctly |
| Other files | Hex or existing text patch | Length and SHA-256 when readable | Same-offset bytes, single insertion or deletion notice | No | None | No other specialized support implied |

Hex shows UTF-8 and hexadecimal search, adjustable row width, byte and ASCII columns, offset navigation, unsigned numeric readings, copy and a high-nibble histogram for files containing zero bytes. Navigation retains up to 4096 differing regions. A single contiguous addition or deletion is reported if the suffix matches. Align common suffix can insert blank positions after the common prefix for a single insertion or deletion. For unavailable inputs, consult the Preview error before interpreting an empty side.

UV inspection uses the selected base color coordinates. Up to four maps of 4 MiB each and at most 4096 pixels per edge are reduced to 1024 pixels per edge. Sampling is affine, without material factor modulation. ORA isolation displays the layer PNG at its own dimensions without canvas offsets. Waveforms compare peak magnitudes across normalized time, without phase alignment. Playback speed changes pitch.

## Workbench verification

The screenshots show the actual file review panels rendering a synthetic pyramid. Changes compares the index and working tree. History compares two commits. The middle revision is shared between these views.

![Model selected in Changes](images/model-changes.png)

![Model selected in History](images/model-history.png)

![Expanded History](images/model-expanded.png)

The inventory fixture changes the same quantity from 2 to 5 in the selected commit and from 5 to 8 in the working tree.

![Table in Changes](images/table-changes.png)

![Table in History](images/table-history.png)

The first standalone capture harness stopped responding. It issued a window command from an input callback. The later harness reads the event, leaves the callback and then requests close. It ran the three panel captures in one process and exited normally. Both harnesses were local test artifacts. The application does not launch them.

## Design and limits

The static registry in src/review/registry.rs selects image, inspector, gallery and audio routes. Filename lookup runs without I/O. On the worker, supported signatures and structural checks can override suffixes. Detection examines up to 4096 leading bytes and, for ZIP, the final 65557 bytes and up to 512 central directory records. It does not decompress entries. MIME labels cover selected formats and are hints. Ambiguous inputs fall back to the suffix. The Details menu adds capabilities discovered after decoding. The registry does not yet describe every per-format control or accessibility feature.


- Source, Preview and HistoryLoad live in src/review.rs. Changes and History share the same rendering and decoding modules. A worktree file and a Git blob are distinct sources. Blob reads pin the object ID before checking size. Related paths preserve the original revision. Files read across a mutable index or worktree are not an atomic snapshot.
- A serial worker handles patches for Changes, commit previews, content analysis, image channels and thumbnails. It accepts 128 waiting jobs. Dropping a request skips queued work and discards late responses. Pair analysis checks cancellation between revisions and every 64 KiB during byte comparison. Individual decoders already running still finish. After eight normal jobs a waiting thumbnail gets a turn. Worker-local content caches reuse raster pages and selected independent assets with estimated budgets of 32 MiB and 24 MiB respectively, each capped at 128 entries. Reads and hashing still occur. There is no disk cache. A slow decoder can delay later requests. The summary checks cancellation between sources and stops starting new sources once sampled content reaches 64 MiB. The last source can cross that threshold. Estimates and counters describe only the loaded sample.
- Asset summary counts paths registered for image or structured inspection and measures a sample of up to 16 comparison pairs. Staged and unstaged groups are separate. Reopen the summary after edits. The gallery and timeline retain visible tiles. Raster thumbnails have a 3 MiB worker cache keyed by content, filename and resolution. Revisions shows up to 64 matching commits across refs or can follow Git rename detection from one commit or HEAD. References uses an explicit local Git grep for filename candidates, capped at 512 paths per side and 1 MiB of output. There is no automatic historical restoration or persistent reverse reference index.
- Input is capped at 32 MiB per side. Most structured text is limited to 2 MiB, 4096 properties, 256 characters per key and 512 per value. Truncation and duplicate keys can hide changes. Check hashes or Patch. The Office reader accepts up to 2 MiB per member and 8 MiB total. ZIP member data stays in memory.
- Image differences use the displayed RGBA8 previews, independently scaled down to 1600 pixels per edge. The top left is the origin. Transparent pixels use premultiplied colors. Pixels outside one version count as changed. The 1:1 control refers to the preview raster. Animation caps are 2048 pixels per edge, 240 frames and 32 MiB of retained pixels per side. Aseprite applies the frame and pixel limits to the whole file. Very short delays are clamped to 10 ms. Mesh views show about 4000 triangles and use face depth sorting rather than a depth buffer.
- Standard Git LFS v1 pointers with three lines use the default objects directory under the common Git directory, including linked worktrees. Size and SHA-256 must match. Alternate stores and remote retrieval are unsupported. Patches can still show pointer text. Up to twelve direct references plus up to twelve material texture paths are checked with a 2 MiB cap per resource. Absolute paths, traversal outside the root, symlinked folders, nested repositories and network schemes are rejected by the reference reader.
- No preview plugin loader, shell scripts from assets, SQL, macros, shaders or notebook code are executed by these readers. Decoders run inside the application. These limits do not provide process isolation, hard CPU deadlines or protection against every concurrent filesystem replacement. Existing Git commands outside these readers still use the checkout environment.

## Optional builds and licensing

Use a stable Rust toolchain and the desktop requirements from the README. The default build omits audio output and PDF rendering. Add either feature independently or use both.

~~~sh
cargo build --locked --release
cargo build --locked --release --features audio-output,pdf-preview
cargo test --locked --release --all-features review::
~~~

Audio uses the default operating system device. Linux development builds need ALSA headers such as libasound2-dev. The [PDF renderer](https://docs.rs/hayro/0.10.0/hayro/) is built without embedded fallback fonts or CMaps. Rebuild without the feature to remove it. No automatic downloads or installers are used at runtime. The desktop workflow tests both components and packages the default build.

Direct preview dependencies in Cargo.lock include image, flate2, ttf-parser, resvg, Rodio and Hayro under MIT or Apache-2.0, asefile, quick-xml and serde_yaml_ng under MIT, and csv under MIT or Unlicense. Symphonia audio codecs are MPL-2.0. This inventory does not replace a release review of transitive dependencies, notices or local codec requirements. No FFmpeg binaries, proprietary SDKs, downloaded fonts or third-party example assets were added. The local eframe patch and its license are unchanged.

Relevant format references include the [glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html), [AVI RIFF reference](https://learn.microsoft.com/en-us/windows/win32/directshow/avi-riff-file-reference) and [SQLite file format](https://www.sqlite.org/fileformat.html).

## Delivery by phase

The format matrix above is the list of available readers. The inventory below retains the other requested formats. Unless a row explicitly describes a dedicated reader, use the generic file comparison. A checked item denotes a working capability within the stated limits.

| Phase | Implementation and source | Outstanding scope |
|---|---|---|
| 1. Shared infrastructure | src/changes.rs and src/review.rs route selected files into the same Preview. src/review/assets/mod.rs coordinates inspection and comparison. | Broader signature coverage, decoder isolation, strict cancellation, persistent cache |
| 2. Images and animation | src/review/images.rs, vector.rs, composite.rs, assets/animation.rs and ase.rs handle still and frame controls. | Full layer stack, lossless high-depth inspection, tiled originals, advanced animation editing controls |
| 3. Models and materials | assets/gltf.rs, formats.rs and plot.rs decode and display bounded geometry. | Animated transforms, physically based materials, perspective-correct textures, rigging, animation and other importers |
| 4. Audio and video | assets/audio.rs, spectrum.rs and avi.rs provide opt-in sound and silent Motion JPEG. | General video decoding, synchronized audio/video, tracker inspection and MIDI playback |
| 5. Developer and data | assets/binary.rs, data.rs, headers.rs, locale.rs, package.rs, sqlite.rs and text.rs compare file content. | Multi-operation byte alignment, full relational navigation, complete schema resolution, dependency graphs and certificate validation |
| 6. Documents and design | src/review/pdf.rs, assets/office.rs, document.rs and drawing.rs cover page rendering, text and samples. | Faithful office layout, adjustable type specimens, layered design sources |
| 7. Games | assets/drawing.rs, science.rs and text.rs handle tile grids, voxel points and selected scene fields. | Tileset artwork, editable layer visibility, engine-specific hierarchy, effects and skeletal playback |
| 8. Technical formats | assets/engineering.rs, spatial.rs and science.rs provide paths, mesh and tensor inspection. | Full CAD solids, electronics connectivity, richer scientific and spatial formats |
| 9. Git workflows | src/review/gallery.rs, summary.rs, assets/thumb.rs and timeline.rs add previews and revision comparisons. Slideshow advances adjacent pairs every four seconds. Blob sizes use one local Git batch query. | Resolved reverse dependency graph, historical restore and export, more per-format summary metrics |
| 10. Components | Cargo.toml, Cargo.lock, src/desk.rs, src/main.rs, src/themes.rs and desktop-build.yml add optional components, preferences and CI. | Component lifecycle UI, signed distribution, additional package and license reviews |
| 11. Quality | Temporary Git fixtures, malformed inputs, layout checks, workbench screenshots and release tests. | Native macOS and Linux, actual audio hardware, sustained memory and latency profiling, accessibility and comprehensive corpus testing |

Real external constraints include lack of macOS and Linux desktop environments in this Windows session, no verified audio device test, and no validated redistribution rights for additional proprietary SDKs. These limit validation or distribution. Other missing capabilities are unfinished engineering work. No files were published or signed. FFmpeg, ffprobe, Blender and ImageMagick were unavailable on PATH during verification. The built-in readers do not require them.

## Experimental preview limits

These checklist entries cover the subsets described here. A container name alone does not guarantee playback. Format coverage does not imply distribution clearance.

- Audio builds add AAC-LC, M4A, ADPCM WAV and supported Matroska audio streams. Opus is unavailable. The added Symphonia codecs use MPL-2.0. The EXR decoder uses BSD-3-Clause.
- Joint playback uses glTF buffer zero and float TRS keys with step or linear sampling, simple Spine timelines and the first DragonBones armature. It omits constraints and mesh deformation. ASCII FBX, COLLADA triangles and USDA polygons use local coordinates. USDZ uses the first sorted USDA member. Particle Designer playback approximates gravity with dots.
- MusicXML and ABC show pitches in sequence without full engraving or sound. Tracker previews inspect order and pattern data. WOFF1 expansion is capped at 16 MiB. Font header fields describe the first face.
- EPUB follows up to 32 local UTF-8 spine chapters within 4 MiB. RTF extraction handles basic Latin and Unicode escapes. Embedded pictures include small ZIP images, first supported ID3 art and stored notebook PNG or JPEG outputs. ZIP rename inference requires unique verified payloads within 64 files and 4 MiB per side.
- Classic NetCDF CDF1 and CDF2 sample fixed arrays only. SQLite row counts require a complete walk within 256 pages per table. Timeline statistics cover the first eight revisions. Exporting a revision preserves raw pointers.

## Windows verification record

### Current checklist pass

Windows locked offline release tests passed with default features (258) and all features (260), each skipping three opt-in integrations. The default release executable measured 18,008,064 bytes. Formatting, three site tests and Git whitespace checks passed. Cargo reported an unused cc build dependency. Test coverage includes synthetic EXR pixels, merge parents, changed working files, frame timing, skeleton cycles, schema changes and headless egui views. Physical audio, native desktop appearance, macOS and Linux remain unverified.

### Previous checklist pass

The default Windows release build succeeded. The offline locked release suites passed 226 tests with default features and 227 with all features. Each skipped the three opt-in service tests. Formatting, all three Python site tests and the Git whitespace check passed. The suites include headless egui layout checks, temporary Git repositories, bounded XML and ZIP handling, nested message changes, SQL schema relationships, ODS repetition, notebook cell IDs, NumPy indices and slices, and ONNX graph construction. These results do not establish native window behavior, physical audio output, performance on large repositories or non-Windows compatibility. Cargo warned about the unused cc dependency.

### Earlier runs

After the registry and cooperative cancellation changes, the default locked release suite passed 190 tests with three ignored. The default release build succeeded. New fixtures cover mixed-case filenames, conflicting headers, truncated ZIP directories, PNG detection under a .bin filename and cancellation between revisions and during byte comparison. The optional build figures below predate these changes.

The locked release suite passed 185 tests in 27.31 seconds with defaults and 186 in 47.36 seconds with both features. Each skipped three ignored tests. Fixtures cover the shared inline panels at narrow and wide widths, transformations and cycles, relative material libraries, keyed row alignment, sparse worksheets, diagram parsing, clip ranges, audio levels, linked-worktree LFS and tracked filename searches in commits, the index and the working tree. Native screenshots show selection in both panels for models and CSV. The updated model capture ran in a separate timed harness with a temporary repository and exited normally. The CSV captures are from the preceding build. These checks do not exercise every viewer interactively.

Both locked Windows release builds succeeded. The default executable measured 15,308,800 bytes. The build with audio and PDF measured 22,965,248 bytes. The new optional build was saved as target/release/ilmek-inline.exe, leaving older viewer executables untouched. Timings exclude compilation and do not measure decoder latency. Cargo reported an unused cc dependency. Formatting, three Python site tests and the Git whitespace check passed. No native package installation, signing or non-Windows execution was tested.

## Outstanding work

A checked item identifies a capability within the subset described above. For example, glyph changes cover the rendered sample, ZIP comparisons cover selected member prefixes, and database changes cover sampled rows. A check does not imply complete format compatibility or independent platform validation. Open items are not all technical blockers. Missing features include full layer editing controls, full material and texture resolution, skeletal animation, large-image tiling, advanced media codecs, database overflow pages and WAL files, richer document layout, full game engine and CAD importers, most proprietary and scientific formats, semantic reverse dependencies, restoration, accessibility, resource profiling and cross-platform desktop validation. Unsupported formats retain the patch and byte views. Codec or SDK redistribution rights have not been established for additional proprietary components.


## Core architectural requirements
- [x] File format detection.
- [x] Viewer registration.
- [x] Viewer capability discovery.
- [x] File loading.
- [x] Revision-aware resource resolution.
- [x] Metadata extraction.
- [x] Thumbnail generation.
- [x] Asynchronous decoding.
- [ ] GPU resource management.
- [x] Interactive rendering.
- [x] Playback state.
- [x] Format-aware comparison.
- [x] Background analysis.
- [x] Caching.
- [ ] Cancellation.
- [ ] Error recovery.
- [ ] Resource limits.
- [x] Optional viewer components.
- [ ] Future format extensions.
- [x] Preview source.
- [x] Preview request.
- [x] Preview result.
- [x] Preview revision.
- [x] Preview pair.
- [x] Preview viewer.
- [x] Preview capabilities.
- [x] Asset metadata.
- [x] Asset dependencies.
- [x] Comparison result.
- [x] Thumbnail request.
- [x] Playback controller.
- [x] Preview cache.
- [x] Resource budget.
- [x] Viewer settings.

### Format detection
- [x] File extension.
- [x] Case-insensitive extension matching.
- [x] File signatures and magic bytes.
- [x] MIME type where useful.
- [x] File structure.
- [x] Container contents.
- [x] Safe lightweight header inspection.
- [x] Contextual filenames.
- [x] Repository-relative paths.

### Viewer capabilities
- [x] Single-version preview.
- [x] Side-by-side comparison.
- [x] Before and After.
- [x] Overlay.
- [x] Difference.
- [x] Wipe comparison.
- [x] Blink comparison.
- [x] Synchronized navigation.
- [x] Playback.
- [x] Metadata.
- [x] Dependencies.
- [x] Thumbnails.
- [x] Raw content.
- [x] Semantic comparison.
- [x] Export where appropriate.
- [ ] Accessibility information.

## Git integration and revision correctness
- [x] Working tree files.
- [x] Untracked files.
- [x] Staged files.
- [x] Git index contents.
- [x] HEAD revisions.
- [x] Historical Git blobs.
- [x] Arbitrary commit revisions.
- [x] Initial commits.
- [x] Merge commits.
- [x] Added files.
- [x] Deleted files.
- [x] Renamed files.
- [x] Copied files.
- [ ] Type changes.
- [x] Binary files.
- [x] Git LFS files.
- [x] Files with missing historical dependencies.
- [x] Linked worktrees.
- [x] Relevant submodule boundaries.
- [x] Unstaged changes normally compare the index to the working tree.
- [x] Staged changes normally compare HEAD to the index.
- [x] History normally compares a commit with its parent.
- [x] Initial commits compare against an empty tree.
- [x] Merge commits preserve Ilmek's current parent selection behavior.

## UI and UX design requirements
- [ ] Sleek.
- [ ] Minimal.
- [ ] Modern.
- [ ] Understandable.
- [ ] Discoverable.
- [ ] Responsive.
- [ ] Consistent.
- [ ] Accessible.
- [ ] Visually balanced.
- [ ] Efficient for frequent use.
- [ ] Comfortable for both beginners and advanced users.

### Shared preview layout

### Contextual controls
- [x] Dropdowns.
- [x] Popovers.
- [x] Overflow menus.
- [x] Collapsible sections.
- [x] Optional inspector panels.
- [x] Context menus.

### Responsive layout
- [ ] Narrow application windows.
- [ ] Wide desktop windows.
- [ ] High-DPI displays.
- [ ] Different display scaling settings.
- [x] Expanded preview mode.
- [x] Split views.
- [x] Single-version views.
- [ ] Multiple operating systems.
- [ ] Light and dark themes.
- [ ] Existing custom Ilmek themes.
- [x] Move secondary actions into overflow menus.
- [x] Compact optional metadata.
- [x] Collapse inspectors.
- [ ] Adapt comparison orientation when useful.
- [ ] Preserve access to essential controls.
- [ ] Prevent labels and controls from overlapping.
- [ ] Avoid unnecessary horizontal scrolling.
- [ ] Keep the preview area useful.

### Shared comparison modes
- [x] Split.
- [x] Before.
- [x] After.
- [x] Overlay.
- [x] Difference.
- [x] Wipe slider.
- [x] Blink.
- [x] A/B switching.
- [x] Semantic changes.
- [x] Raw comparison.
- [x] Zoom.
- [x] Pan.
- [x] Camera movement.
- [x] Scroll position.
- [x] Playback.
- [x] Frame selection.
- [x] Page navigation.
- [x] Timeline navigation.

### Visual feedback
- [x] Immediate lightweight loading states.
- [x] Progress indicators for expensive operations.
- [x] Helpful empty states.
- [x] Clear missing dependency messages.
- [ ] Unsupported format explanations.
- [ ] Corrupt file explanations.
- [x] Resource limit explanations.
- [x] Optional component installation information.
- [x] Retry actions.
- [x] Cancellation for expensive work.
- [x] Clear Before and After labels.
- [x] Compact change summaries.

### Accessibility
- [ ] Keyboard navigation.
- [ ] Visible focus indicators.
- [ ] Accessible labels.
- [ ] Adequate contrast.
- [ ] Mouse and trackpad interactions.
- [ ] Meaningful tooltips.
- [x] Reduced motion preferences.
- [ ] Color-independent change indicators.
- [ ] Appropriate font sizes.
- [ ] Predictable focus behavior.
- [x] Space for playback.
- [x] Left and Right for stepping.
- [x] F for fit.
- [x] 1 for actual size.
- [x] Escape to leave an expanded preview.
- [x] Plus and Minus for zoom.

## Advanced image preview and comparison
- [x] PNG
- [x] JPEG
- [x] JPG
- [x] BMP
- [x] GIF
- [x] WebP
- [x] ICO
- [x] TIFF
- [x] TGA
- [x] QOI
- [ ] AVIF
- [ ] HEIC
- [ ] HEIF
- [x] SVG (shapes only)
- [x] SVGZ (shapes only)
- [x] HDR
- [x] EXR
- [x] DDS
- [x] KTX
- [x] KTX2
- [x] ICNS
- [ ] DNG
- [ ] Common RAW photography formats
- [x] Fit to view.
- [x] Actual size.
- [ ] Smooth zoom.
- [x] Pixel-perfect zoom.
- [x] Nearest-neighbor sampling.
- [x] Synchronized pan and zoom.
- [x] Checkerboard transparency.
- [x] Custom background colors.
- [x] Black and white backgrounds.
- [x] Pixel grid.
- [x] Pixel coordinate display.
- [x] Color picker.
- [x] Hex, RGB and RGBA values.
- [x] Individual channel inspection.
- [x] Alpha channel visualization.
- [x] Image dimensions.
- [x] Color depth.
- [x] Color space.
- [x] EXIF information.
- [x] Orientation handling.
- [x] Histogram.
- [x] Compression and file size information.
- [x] Multiple embedded image selection where applicable.
- [x] HDR exposure and tone mapping.
- [ ] High-resolution inspection with safe memory limits.

### Image comparison
- [x] Side-by-side comparison.
- [x] Synchronized zoom and pan.
- [x] Wipe slider.
- [x] Opacity overlay.
- [x] Blink comparison.
- [x] Absolute difference image.
- [x] Amplified difference.
- [x] Difference heatmap.
- [x] Changed pixel percentage.
- [x] Changed region bounding boxes.
- [x] Adjustable difference threshold.
- [x] Alpha-aware comparison.
- [ ] Optional perceptual difference metrics.
- [x] Before and After pixel values under the cursor.
- [x] Dimensions and file size comparison.

### Layered artwork
- [x] Photoshop PSD.
- [x] Photoshop PSB.
- [x] Krita KRA.
- [ ] GIMP XCF.
- [x] OpenRaster ORA.
- [ ] Other practical layered artwork formats.
- [x] Embedded composite previews.
- [x] Embedded thumbnails.
- [x] Layer hierarchy.
- [x] Layer visibility.
- [x] Layer opacity.
- [x] Blend mode information.
- [x] Layer dimensions.
- [x] Added and removed layers.
- [x] Modified layer detection.
- [x] Layer ordering changes.
- [x] Composite image comparison.

## Aseprite, sprites and animated images
- [x] .ase
- [x] .aseprite
- [x] Animated GIF
- [x] Animated WebP
- [x] APNG
- [x] Sprite sheets
- [x] Common sprite atlas definitions
- [x] Image sequences
- [x] Play and pause.
- [x] Previous and next frame.
- [x] Seekable frame timeline.
- [x] Frame number.
- [x] Frame duration.
- [x] Animation speed.
- [x] Loop playback.
- [x] Ping-pong playback.
- [x] Animation tag selection.
- [x] Tag direction.
- [ ] Layer visibility.
- [x] Layer hierarchy.
- [x] Onion skinning.
- [x] Palette inspection.
- [x] Pixel-perfect rendering.
- [x] Pixel grid.
- [x] Transparency controls.
- [x] Canvas dimensions.
- [x] Slice information where supported.
- [x] Linked cel handling.
- [x] Frame thumbnails.
- [x] Sprite sheet grid configuration.
- [ ] Automatic sprite slicing where reliable.
- [x] Sprite atlas region selection.

### Animation comparison
- [x] Synchronized playback.
- [x] Frame-by-frame comparison.
- [x] Timeline highlighting for changed frames.
- [x] Added and removed frame detection.
- [x] Frame duration changes.
- [x] Animation tag changes.
- [x] Layer changes.
- [x] Layer reordering.
- [x] Palette differences.
- [x] Pixel differences.
- [x] Onion-skin comparison between revisions.
- [x] Changed sprite atlas regions.
- [x] Comparison by frame index or playback time.

## Interactive 3D model viewer
- [x] GLB
- [x] glTF
- [x] OBJ
- [x] MTL
- [x] STL
- [x] PLY
- [x] FBX
- [x] COLLADA DAE
- [x] 3MF
- [x] USD
- [x] USDA
- [ ] USDC
- [x] USDZ
- [ ] Blender .blend
- [ ] Additional common interchange formats

### Camera and navigation
- [x] Orbit.
- [x] Pan.
- [x] Zoom.
- [x] Frame selected object.
- [x] Frame entire model.
- [x] Reset camera.
- [x] Perspective projection.
- [x] Orthographic projection.
- [x] Front view.
- [x] Back view.
- [x] Left view.
- [x] Right view.
- [x] Top view.
- [x] Bottom view.
- [x] Isometric view.
- [x] Camera presets.
- [x] Orientation indicator.
- [x] Optional turntable rotation.
- [x] Configurable field of view.
- [x] Sensible automatic framing.

### Rendering modes
- [x] Textured.
- [x] Solid.
- [x] Unlit.
- [x] Physically based rendering.
- [x] Wireframe.
- [x] Wireframe overlay.
- [x] Matcap.
- [x] Flat shading.
- [x] Smooth shading.
- [ ] Vertex colors.
- [x] Face orientation.
- [x] Normal visualization.
- [x] UV checker.
- [x] Depth visualization.
- [ ] Transparency inspection.
- [x] Backface visualization.
- [x] Silhouette mode.
- [x] Backface culling.
- [x] Grid.
- [x] Axes.
- [x] Bounding boxes.
- [x] Vertex normals.
- [x] Face normals.
- [ ] Tangents.
- [x] Mesh edges.
- [x] Skeletons.
- [x] Bones.
- [x] Joint hierarchy.
- [ ] Skinning weights.
- [ ] Collision meshes where identifiable.
- [x] Cross-section clipping.
- [x] Exploded view for multipart assets.
- [x] Individual mesh visibility.
- [x] Solo selected mesh.
- [x] Material isolation.

### Lighting
- [x] Adjustable light direction.
- [x] Light intensity.
- [x] Ambient lighting.
- [x] Environment selection.
- [x] Neutral studio lighting.
- [ ] HDRI environment support.
- [x] Exposure controls.
- [x] Background selection.
- [ ] Optional shadows.
- [x] Optional ground plane.

### Model hierarchy and statistics
- [x] Scene hierarchy.
- [x] Nodes.
- [x] Meshes.
- [x] Materials.
- [x] Textures.
- [x] Animations.
- [x] Skeletons.
- [x] Bones.
- [x] Vertex count.
- [x] Triangle count.
- [x] Index count.
- [x] Primitive count.
- [ ] UV sets.
- [x] Model dimensions.
- [x] Bounding boxes.
- [x] Transforms.
- [x] Texture resolution.
- [x] Estimated memory usage.
- [x] File size.
- [x] Missing resources.
- [x] Validation warnings.

### UV inspection
- [x] UV layout preview.
- [ ] UV set selection.
- [ ] UV islands.
- [x] Texture overlays.
- [x] Checker texture.
- [x] UV coordinate inspection.
- [x] UV changes between revisions where feasible.

### 3D animation
- [x] Animation clip selection.
- [x] Playback.
- [x] Pause.
- [x] Timeline seeking.
- [x] Frame stepping.
- [x] Looping.
- [x] Playback speed.
- [x] Skeleton visualization.
- [ ] Bind pose.
- [x] Rest pose.
- [x] Skeletal animation.
- [ ] Morph targets.
- [ ] Blend shapes.
- [x] Animation duration.
- [x] Keyframe information.
- [x] Animation channel inspection.

### 3D comparison
- [x] Synchronized cameras.
- [x] Synchronized lighting.
- [x] Synchronized animation playback.
- [x] Side-by-side rendering.
- [x] Before and After.
- [ ] Transparent overlay.
- [x] Ghost rendering.
- [x] Wireframe overlay between revisions.
- [x] Geometry change visualization.
- [ ] Added and removed meshes.
- [x] Mesh hierarchy changes.
- [x] Transform changes.
- [x] Material changes.
- [x] Texture changes.
- [x] Animation clip changes.
- [x] Skeleton changes.
- [x] Bone changes.
- [x] Vertex count changes.
- [x] Triangle count changes.
- [x] Bounding volume changes.
- [x] File size differences.
- [x] Estimated GPU memory differences.
- [ ] Surface distance heatmaps where feasible.

## Materials and texture inspection
- [x] MTL.
- [x] glTF materials.
- [x] Embedded GLB materials.
- [x] Unity material definitions.
- [x] Godot material resources.
- [x] MaterialX.
- [ ] Common PBR texture sets.
- [ ] Substance material archives where legitimate support exists.
- [x] DDS.
- [x] KTX.
- [x] KTX2.
- [x] EXR.
- [x] HDR.
- [x] TGA.
- [x] Common GPU texture compression formats.

### Material preview
- [x] Sphere.
- [x] Cube.
- [x] Plane.
- [x] Cylinder.
- [x] Relevant model geometry.
- [x] Additional useful preview meshes.
- [x] Orbit and zoom.
- [x] Environment selection.
- [x] Lighting direction.
- [x] Exposure.
- [x] Texture tiling.
- [x] UV scaling.
- [x] Roughness inspection.
- [x] Metallic inspection.
- [x] Ambient occlusion.
- [ ] Normal map inspection.
- [ ] Height map inspection.
- [ ] Emissive map inspection.
- [ ] Displacement preview where available.
- [ ] Alpha behavior.
- [x] Material parameter inspection.

### Texture inspection
- [x] R, G, B and A channel isolation.
- [x] Packed texture inspection.
- [x] ORM and common packed channel presets.
- [x] Normal map visualization.
- [x] Normal map convention selection.
- [x] Linear and sRGB inspection.
- [x] Mipmap navigation.
- [x] Texture array layer selection.
- [x] Cubemap face selection.
- [ ] Cubemap environment preview.
- [x] Seamless tiling preview.
- [x] Repeated 2x2, 3x3 and custom grids.
- [x] Texture dimensions.
- [x] Compression information.
- [x] Estimated GPU memory.
- [x] HDR exposure controls.

### Automatic material grouping

### Material comparison
- [x] Synchronized preview mesh.
- [x] Synchronized lighting.
- [x] Synchronized camera.
- [x] Changed material parameters.
- [x] Added and removed maps.
- [x] Texture resolution changes.
- [ ] Channel differences.
- [x] Material visual comparison.
- [ ] Tiling differences.
- [x] Estimated memory changes.

## Audio and music viewer
- [x] WAV
- [x] MP3
- [x] FLAC
- [x] OGG Vorbis
- [ ] Opus
- [x] AAC
- [x] M4A
- [x] AIFF
- [ ] Other practical audio formats
- [x] ADPCM variants
- [ ] Relevant game audio containers
- [x] MIDI
- [x] MID
- [x] MOD
- [x] XM
- [x] IT
- [x] S3M

### Audio player
- [x] Play and pause.
- [x] Stop.
- [x] Seekable waveform.
- [x] Current time and duration.
- [x] Volume.
- [x] Mute.
- [x] Playback speed.
- [x] Looping.
- [x] Loop region selection.
- [x] Zoomable waveform.
- [x] Channel selection.
- [x] Stereo and mono inspection.
- [x] Individual channel waveforms.
- [x] Peak meter.
- [x] Spectrogram.
- [x] Frequency visualization.
- [x] Audio metadata.
- [x] Album artwork where embedded.
- [x] Sample rate.
- [x] Bit depth.
- [x] Bitrate.
- [x] Channel count.
- [x] Codec.
- [x] Clipping detection.
- [x] Silence detection.
- [ ] Loudness information where supported.

### Audio comparison
- [x] A/B switching.
- [x] Shared playback position.
- [ ] Synchronized playback.
- [x] Overlay waveforms.
- [x] Side-by-side waveforms.
- [x] Difference waveform.
- [x] Changed region detection.
- [x] Spectrogram comparison.
- [x] Duration comparison.
- [ ] Loudness comparison.
- [x] Sample rate comparison.
- [x] Channel layout comparison.
- [x] Leading and trailing silence changes.
- [x] Clipping changes.
- [x] Optional level-matched listening.
- [x] Optional time alignment.

### MIDI and tracker music
- [x] Piano roll.
- [x] Track list.
- [x] Instrument information.
- [x] Tempo.
- [x] Time signatures.
- [x] Note inspection.
- [x] Pattern information.
- [x] Timeline.
- [ ] Playback using appropriately licensed local resources.
- [x] Track comparison.
- [x] Note and timing comparison.

## Video viewer
- [x] MP4
- [ ] WebM
- [x] MOV
- [ ] MKV
- [x] AVI
- [ ] MPEG
- [ ] OGV
- [x] Relevant image sequences

### Video playback
- [x] Play and pause.
- [x] Seek.
- [x] Timeline.
- [x] Current position and duration.
- [x] Frame stepping.
- [x] Previous and next frame.
- [x] Playback speed.
- [x] Loop.
- [x] Loop region.
- [ ] Volume.
- [ ] Mute.
- [x] Expanded viewing.
- [ ] Fullscreen where appropriate.
- [x] Fit and actual size.
- [x] Aspect ratio handling.
- [x] Frame number.
- [x] Timecode.
- [x] Thumbnail timeline.
- [ ] Audio track selection.
- [ ] Subtitle selection.
- [x] Resolution.
- [x] Codec.
- [x] Frame rate.
- [x] Bitrate.
- [x] Color space information.
- [x] Rotation metadata.
- [x] HDR information where supported.

### Video comparison
- [x] Synchronized playback.
- [x] Synchronized seeking.
- [x] Side-by-side video.
- [x] Wipe slider.
- [x] Overlay.
- [x] Difference blend mode.
- [x] Frame difference heatmap.
- [x] Frame-by-frame comparison.
- [x] Matching by timestamp.
- [x] Matching by frame index.
- [x] Changed time range detection.
- [x] Resolution comparison.
- [x] Codec comparison.
- [x] Frame rate comparison.
- [x] Duration comparison.
- [x] Bitrate comparison.
- [x] Dropped or duplicated frame analysis where feasible.
- [x] Audio track comparison.
- [x] Optional temporal alignment.

## Documents and publishing formats
- [x] PDF.
- [x] DOCX.
- [x] ODT.
- [x] PPTX.
- [x] ODP.
- [x] Markdown.
- [x] AsciiDoc.
- [x] LaTeX source.
- [x] Existing compiled LaTeX output.
- [x] EPUB.
- [x] RTF where practical.

### Document viewer
- [x] Page navigation.
- [ ] Page thumbnails.
- [x] Zoom.
- [ ] Fit width.
- [x] Fit page.
- [x] Continuous scrolling.
- [x] Table of contents.
- [x] Search.
- [x] Text selection.
- [x] Copy.
- [x] Embedded image display.
- [x] Document metadata.
- [x] Link inspection.
- [x] Slide navigation.
- [x] Speaker notes where applicable.
- [x] Chapter navigation.
- [x] Headings.
- [ ] Lists.
- [ ] Tables.
- [ ] Task lists.
- [x] Code blocks.
- [x] Syntax highlighting.
- [x] Images.
- [x] Links.
- [ ] Footnotes.
- [ ] Mathematical expressions where supported.
- [ ] Mermaid diagrams where supported.

### Document comparison
- [x] Side-by-side pages.
- [x] Synchronized scrolling.
- [x] Visual page overlay.
- [x] Page difference heatmaps.
- [ ] Paragraph additions and deletions.
- [x] Text differences.
- [x] Changed embedded images.
- [x] Added and removed pages.
- [x] Slide additions and deletions.
- [ ] Slide reordering.
- [x] Structural document changes.
- [ ] Style changes where reliably supported.

## Structured data and spreadsheets
- [x] CSV.
- [x] TSV.
- [x] XLSX.
- [x] ODS.
- [x] JSON.
- [x] JSONL.
- [x] XML.
- [x] YAML.
- [x] TOML.
- [ ] Parquet.
- [ ] Other useful structured data formats.

### Table viewer
- [x] Virtualized rows and columns.
- [x] Resizable columns.
- [x] Sort.
- [x] Filter.
- [x] Search.
- [x] Frozen headers.
- [x] Row numbers.
- [x] Sheet selection.
- [x] Column types.
- [x] Value inspection.
- [x] Copy cell.
- [x] Copy row.
- [x] Primary key selection.
- [x] Changed rows only.
- [x] Added rows only.
- [x] Removed rows only.
- [x] Column visibility.
- [x] Basic summary statistics.
- [x] Simple charts and distributions.
- [x] Formula inspection where applicable.
- [x] Cached formula results where available.

### Structured tree viewer
- [x] Expand and collapse.
- [x] Search by key.
- [x] Search by value.
- [x] Expand changed branches.
- [x] Collapse unchanged branches.
- [x] Breadcrumb paths.
- [x] Copy key.
- [x] Copy value.
- [x] Copy property path.
- [x] Type indicators.
- [x] Pretty-printed text.
- [x] Original source.
- [x] Schema inspection where available.
- [x] Array navigation.

### Semantic comparison
- [x] Added and removed properties.
- [x] Changed values.
- [x] Changed value types.
- [x] Moved properties where detectable.
- [x] Array comparison.
- [x] Object comparison.
- [x] Row matching using selected keys.
- [x] Added and removed rows.
- [x] Added and removed columns.
- [x] Cell-level differences.
- [x] Schema changes.
- [x] Sheet changes.
- [x] Formula changes.
- [x] Optional ignoring of insignificant formatting.
- [x] Optional object key ordering normalization.
- [x] Configurable numeric tolerance where appropriate.

## Database previews
- [x] SQLite.
- [x] SQLite database variants.
- [ ] DuckDB.
- [x] SQL schema files.
- [ ] Additional practical database formats.
- [x] Read-only table browser.
- [x] Table selection.
- [x] Column definitions.
- [x] Schema viewer.
- [x] Row counts.
- [x] Index information.
- [x] Constraints.
- [x] Foreign key relationships.
- [x] Virtualized rows.
- [x] Filtering.
- [x] Search.
- [x] Database size information.
- [x] Schema relationship visualization.
- [x] Added and removed tables.
- [x] Changed columns.
- [x] Index changes.
- [x] Constraint changes.
- [x] Added, removed and changed records.
- [x] Primary key-based row matching.

## Fonts and typography
- [x] TTF.
- [x] OTF.
- [x] WOFF.
- [ ] WOFF2.
- [x] Variable fonts.
- [x] Bitmap fonts.
- [x] Common game font definitions.
- [x] Font collections where practical.
- [x] Editable sample text.
- [x] Font size.
- [x] Light and dark backgrounds.
- [x] Foreground and background controls.
- [x] Uppercase.
- [x] Lowercase.
- [x] Numbers.
- [x] Punctuation.
- [x] Unicode samples.
- [x] Glyph grid.
- [x] Glyph search.
- [x] Unicode code points.
- [x] Individual glyph inspection.
- [x] Font family.
- [x] Font style.
- [x] Weight.
- [x] Variable font axes.
- [x] Font metrics.
- [x] Kerning inspection.
- [x] Character coverage.
- [x] Atlas preview for bitmap fonts.
- [x] Side-by-side sample text.
- [x] Glyph overlay.
- [x] Added glyphs.
- [x] Removed glyphs.
- [x] Changed glyph outlines.
- [x] Font metrics changes.
- [x] Character coverage changes.
- [x] Kerning changes.
- [x] Variable axis changes.
- [x] Font size differences.

## Localization and translations
- [x] PO.
- [x] POT.
- [x] MO.
- [x] XLIFF.
- [x] RESX.
- [x] ARB.
- [x] Localization JSON.
- [x] Android strings.xml.
- [x] Apple strings files.
- [ ] Other recognizable localization formats.
- [x] Key-based comparison.
- [ ] Language selection.
- [x] Side-by-side translations.
- [x] Missing translations.
- [x] Untranslated strings.
- [x] Duplicate keys.
- [x] Changed source strings.
- [x] Added and removed translation keys.
- [x] Placeholder mismatch detection.
- [x] Formatting token validation.
- [x] Plural form inspection.
- [x] Translation completion percentage.
- [x] Search.
- [x] Filtering by status.
- [x] Multiline text.
- [ ] Appropriate Unicode and right-to-left handling.

## Diagrams and technical documentation
- [x] Mermaid.
- [x] Graphviz DOT.
- [x] Draw.io.
- [x] Excalidraw.
- [x] PlantUML.
- [x] SVG.
- [ ] Other practical diagram formats.
- [x] Rendered preview.
- [x] Source preview.
- [x] Fit.
- [x] Zoom.
- [x] Pan.
- [x] Diagram navigation.
- [x] Node inspection.
- [x] Node search.
- [x] Added nodes.
- [x] Removed nodes.
- [x] Renamed nodes.
- [x] Changed connections.
- [x] Modified labels.
- [ ] Layout changes.
- [x] Visual comparison.
- [x] Structural comparison.

## Archives and packages
- [x] ZIP.
- [x] TAR.
- [x] TAR.GZ.
- [x] GZ.
- [ ] 7Z.
- [x] JAR.
- [x] APK.
- [x] NuGet packages.
- [x] VSIX.
- [ ] Other practical archive and package formats.
- [x] Archive directory tree.
- [x] Breadcrumb navigation.
- [x] Search.
- [x] File size.
- [x] Compressed size.
- [x] Compression ratio.
- [x] Entry metadata.
- [x] File type.
- [x] Internal file preview.
- [x] Package manifest preview.
- [x] Nested archive inspection within safe limits.
- [x] Largest file identification.
- [x] Changed entries only.
- [x] Added files.
- [x] Removed files.
- [x] Modified files.
- [x] Renamed entries where reliable.
- [x] Directory changes.
- [x] Internal content differences.
- [x] Compression changes.
- [x] Package metadata changes.
- [x] Identical content with different archive metadata.
- [x] Path traversal.
- [x] Absolute entry paths.
- [x] Symlink escapes.
- [ ] Archive bombs.
- [x] Excessive nesting.
- [x] Extreme compression ratios.
- [x] Excessive file counts.
- [x] Excessive decompressed sizes.
- [x] Corrupt entries.
- [x] Encrypted archive limitations.

## Binary and hexadecimal viewer
- [x] Hexadecimal display.
- [x] ASCII display.
- [x] Offset column.
- [x] Adjustable bytes per row.
- [x] Virtual scrolling.
- [x] Go to offset.
- [x] Search byte sequences.
- [x] Search readable strings.
- [x] Encoding selection.
- [x] Byte selection.
- [x] Copy bytes.
- [x] Copy hexadecimal.
- [x] File signature identification.
- [x] File header information.
- [x] File size.
- [x] Standard file checksums.
- [x] Basic byte distribution information.
- [x] Optional numeric interpretation.
- [x] Endianness selection.
- [x] Highlight changed bytes.
- [x] Added byte ranges.
- [x] Removed byte ranges.
- [x] Navigation between differences.
- [x] Side-by-side offsets.
- [x] Changed byte count.
- [x] Differing regions.
- [x] File size comparison.
- [x] Insertion-aware alignment where practical.

## Game development viewers

### Tilemaps
- [x] Tiled TMX.
- [x] Tiled TMJ.
- [x] TSX.
- [x] Tileset JSON.
- [x] LDtk.
- [ ] Other practical tilemap formats.
- [ ] Rendered maps.
- [x] Zoom and pan.
- [x] Layer visibility.
- [x] Tileset inspection.
- [x] Tile grid.
- [x] Object layers.
- [x] Collision shapes.
- [x] Entity positions.
- [x] Tile properties.
- [x] Changed tiles.
- [x] Added and removed objects.
- [x] Layer differences.
- [x] Map dimensions.
- [x] Tileset changes.
- [x] Chunked map support where applicable.

### Game scenes and prefabs
- [x] Godot TSCN.
- [x] Godot TRES.
- [x] Unity YAML scenes.
- [x] Unity prefabs.
- [x] Unity material files.
- [x] Unity .meta files.
- [ ] Relevant Unreal asset metadata.
- [ ] Other common engine scene formats.
- [x] Object hierarchy.
- [x] Node hierarchy.
- [x] Components.
- [x] Properties.
- [x] Transforms.
- [x] Resource references.
- [x] Added objects.
- [x] Removed objects.
- [x] Changed properties.
- [x] Reparented objects.
- [x] Missing references.
- [x] Asset identifier changes.
- [x] Scene visualization for safely supported structures.

### Skeletal animation
- [x] Spine.
- [x] DragonBones.
- [x] Supported glTF animation.
- [ ] Other compatible animation data formats.
- [x] Bone hierarchy.
- [x] Animation playback.
- [ ] Skin selection.
- [x] Timeline.
- [x] Keyframes.
- [x] Bone transforms.
- [ ] Attachment visibility.
- [x] Animation comparison.
- [x] Skeleton comparison.

### Voxel models
- [x] MagicaVoxel VOX.
- [ ] Additional practical voxel formats.
- [x] Interactive 3D voxel preview.
- [x] Palette.
- [x] Layer inspection.
- [x] Grid.
- [x] Slice views.
- [x] Voxel count.
- [x] Added and removed voxels.
- [x] Changed colors.
- [x] Bounding box differences.

### Shader files
- [x] GLSL.
- [x] HLSL.
- [x] WGSL.
- [x] ShaderLab.
- [x] Godot shaders.
- [ ] Common shader definition formats.
- [x] Syntax-highlighted source.
- [x] Entry point information.
- [x] Uniforms.
- [x] Parameters.
- [x] Resource bindings.
- [x] Includes.
- [x] Property differences.
- [x] Material-related metadata.
- [ ] Safe visualization using trusted built-in rendering paths.

### Particle effects
- [x] Property inspection.
- [x] Emission changes.
- [x] Lifetime changes.
- [x] Color gradients.
- [x] Size curves.
- [x] Velocity parameters.
- [x] Texture dependencies.
- [x] Safe visual simulation for supported declarative formats.
- [x] Parameter comparison.

## Engineering and manufacturing viewers

### CAD
- [x] STEP.
- [x] STP.
- [x] IGES.
- [x] IGS.
- [x] DXF.
- [x] STL.
- [x] 3MF.
- [ ] Other practical CAD interchange formats.
- [x] Interactive model preview.
- [ ] Assembly tree.
- [x] Parts.
- [x] Visibility controls.
- [x] Exploded view.
- [x] Wireframe.
- [ ] Measurements.
- [x] Dimensions.
- [x] Units.
- [x] Cross-sections.
- [x] Orthographic views.
- [x] Geometry comparison.
- [ ] Added and removed parts.
- [ ] Changed component placement.

### 3D printing
- [x] G-code.
- [x] STL.
- [x] 3MF.
- [x] Print layer visualization.
- [x] Layer slider.
- [x] Toolpath preview.
- [x] Travel moves.
- [x] Extrusion paths.
- [x] Estimated material usage.
- [x] Print dimensions.
- [x] Tool changes.
- [x] Layer differences.
- [x] Toolpath changes.

### Electronics
- [x] KiCad PCB.
- [x] KiCad schematic files.
- [x] KiCad symbol and footprint definitions.
- [x] Gerber files.
- [x] Drill files.
- [x] Board preview.
- [x] Schematic preview.
- [ ] Layer visibility.
- [x] Components.
- [x] Footprints.
- [x] Tracks.
- [x] Pads.
- [x] Nets.
- [ ] Board dimensions.
- [x] Added and removed components.
- [ ] Component movement.
- [ ] Changed connections.
- [x] Routing changes.
- [ ] Board outline changes.

## Geographic data and point clouds
- [x] GeoJSON.
- [x] GPX.
- [x] KML.
- [x] GeoTIFF.
- [x] Relevant shapefile components.
- [x] LAS.
- [ ] LAZ where supported.
- [x] PCD.
- [x] PLY point clouds.
- [x] Map preview.
- [x] Zoom and pan.
- [x] Coordinate display.
- [x] Route visualization.
- [x] Points.
- [x] Lines.
- [x] Polygons.
- [x] Bounding boxes.
- [ ] Layer controls.
- [x] Feature properties.
- [x] Elevation profiles where applicable.
- [x] Coordinate reference information.
- [x] Changed boundaries.
- [x] Changed routes.
- [x] Added and removed features.
- [x] Point cloud visualization.
- [x] Point size.
- [x] Point color modes.
- [x] Sampling controls.
- [x] Point cloud comparison.

## Scientific computing and machine learning

### Jupyter notebooks
- [x] Rendered Markdown cells.
- [x] Syntax-highlighted code cells.
- [x] Existing text outputs.
- [x] Embedded images.
- [x] Existing chart outputs.
- [x] Cell metadata.
- [x] Execution counts.
- [x] Collapsible outputs.
- [x] Cell additions and removals.
- [x] Cell movement detection.
- [x] Code changes.
- [x] Output changes.
- [x] Option to ignore execution-count noise.

### Scientific datasets
- [x] NumPy NPY.
- [x] NPZ.
- [ ] HDF5.
- [x] NetCDF.
- [ ] Parquet.
- [ ] Other relevant numerical formats.
- [x] Array shape.
- [x] Data type.
- [x] Dimensions.
- [ ] Dataset hierarchy.
- [x] Metadata.
- [x] Value inspection.
- [x] Slice selection.
- [x] Table preview.
- [x] Heatmaps.
- [x] Histograms.
- [x] Basic statistics.
- [x] Missing value counts.
- [x] Shape changes.
- [x] Data type changes.
- [x] Numerical differences.

### Machine learning models
- [x] ONNX.
- [x] Safetensors.
- [ ] Other safely inspectable model containers.
- [x] Model structure.
- [x] Graph visualization.
- [x] Layer names.
- [x] Tensor names.
- [x] Tensor dimensions.
- [x] Data types.
- [x] Parameter counts.
- [x] File sizes.
- [x] Model metadata.
- [x] Added and removed layers.
- [x] Changed tensor shapes.
- [x] Parameter count differences.

## Developer-focused specialized viewers

### API specifications
- [x] OpenAPI.
- [x] Swagger.
- [x] GraphQL schemas.
- [ ] Relevant API definition formats.
- [x] Endpoint navigation.
- [x] HTTP method indicators.
- [x] Request parameters.
- [x] Response schemas.
- [x] Authentication scheme descriptions.
- [x] Added and removed endpoints.
- [x] Changed parameters.
- [x] Required field changes.
- [x] Response changes.
- [x] Potential compatibility changes.

### Protocol definitions
- [x] Protocol Buffers.
- [x] Avro.
- [x] JSON Schema.
- [x] Related schema definitions.
- [x] Message hierarchy.
- [x] Fields.
- [x] Types.
- [x] Enumerations.
- [x] Field numbers.
- [x] Required and optional fields.
- [x] Added and removed fields.
- [x] Type changes.
- [x] Potential compatibility changes.

### Dependency manifests
- [x] Cargo.toml.
- [x] Cargo.lock.
- [x] package.json.
- [x] package-lock.json.
- [x] yarn.lock.
- [x] pnpm-lock.yaml.
- [x] Python requirements files.
- [x] pyproject.toml.
- [x] Poetry lockfiles.
- [x] Go modules.
- [x] NuGet manifests.
- [ ] Other practical package manifests.
- [x] Added dependencies.
- [x] Removed dependencies.
- [x] Upgrades.
- [x] Downgrades.
- [x] Direct and transitive dependencies where identifiable.
- [x] Version requirement changes.
- [x] Feature changes.
- [x] Dependency source changes.
- [x] Dependency graph differences.
- [x] License metadata already available locally.

### UI layouts
- [x] XAML.
- [x] QML.
- [x] Android XML layouts.
- [ ] Other declarative UI formats.
- [x] Component hierarchy.
- [x] Property inspection.
- [x] Layout changes.
- [x] Added and removed controls.
- [x] Changed bindings as text.
- [ ] Safe static approximation where possible.

### HTML and CSS
- [x] Source preview.
- [x] Safe static rendered preview.
- [x] DOM hierarchy.
- [x] CSS property inspection.
- [x] Structural differences.
- [ ] Rendered visual comparison.

The following behaviors are blocked in static HTML previews.

- [x] JavaScript.
- [x] Remote resource loading by default.
- [x] Arbitrary file access.
- [x] Forms and submissions.
- [x] External navigation without user action.
- [x] Embedded executable content.

### Executables and libraries
- [x] EXE.
- [x] DLL.
- [x] ELF.
- [x] Mach-O.
- [x] File type.
- [x] Architecture.
- [x] Platform.
- [x] Version information.
- [ ] Icons.
- [ ] Embedded descriptive metadata.
- [x] File size.
- [x] Basic section summary.
- [x] Signature presence.
- [x] Metadata comparison.

### Certificates
- [x] CRT.
- [x] CER.
- [x] PEM.
- [x] DER.
- [x] Subject.
- [x] Issuer.
- [x] Validity dates.
- [x] Public certificate metadata.
- [x] Subject alternative names.
- [x] Certificate fingerprints.
- [x] Metadata differences.

### Logs and traces
- [x] LOG.
- [x] JSONL.
- [x] HAR.
- [x] Common structured event logs.
- [x] Virtualized event list.
- [x] Timestamp parsing.
- [x] Severity filtering.
- [x] Search.
- [x] Event counts.
- [x] Request timing summaries.
- [x] Grouping.
- [x] Added and removed events.
- [x] Changed event properties.
- [x] Timeline visualization.

## Additional creative formats

### Subtitles
- [x] SRT.
- [x] VTT.
- [x] ASS.
- [x] SSA.
- [x] Subtitle timeline.
- [x] Start and end times.
- [x] Dialogue.
- [x] Duration.
- [x] Timing differences.
- [x] Overlapping subtitle detection.
- [x] Added and removed dialogue.
- [ ] Optional synchronization with an explicitly selected video.

### Color palettes
- [x] GPL.
- [x] Adobe Swatch Exchange ASE.
- [x] PAL.
- [x] Common palette definitions.
- [x] Color swatches.
- [x] Color names.
- [x] HEX.
- [x] RGB.
- [x] Alpha.
- [x] Palette order.
- [x] Added and removed colors.
- [x] Changed colors.
- [x] Color distance information.
- [x] Copy color values.

### Music notation
- [x] MusicXML.
- [x] ABC notation.
- [ ] Other practical notation formats.
- [x] Rendered notation.
- [x] Measure navigation.
- [x] Instrument selection.
- [x] Structural comparison.
- [x] Changed measures.
- [x] Tempo and time signature changes.

## Git LFS integration
- [x] LFS pointer parsing.
- [x] Object ID.
- [x] Declared file size.
- [x] Local availability.
- [x] Historical LFS revisions.
- [x] Local object lookup.
- [x] Missing object detection.
- [ ] Explicit on-demand retrieval.
- [ ] Download progress.
- [ ] Cancellation.
- [ ] Retry.
- [x] Offline behavior.
- [ ] Cache management.
- [x] Local content verification.
- [x] Separate availability for each comparison side.
- [ ] Command arguments.
- [ ] Logs.
- [ ] Error messages.
- [ ] URLs.
- [ ] Preview metadata.
- [ ] Screenshots.
- [ ] Exported settings.

## Asset dependency awareness
- [x] Embedded dependencies.
- [x] Relative file references.
- [x] Explicit resource references.
- [x] Material relationships.
- [ ] Texture sets.
- [x] Atlas references.
- [x] Engine asset identifiers.
- [ ] Font references.
- [x] Document resources.
- [x] Tilemap dependencies.
- [x] Scene relationships.
- [x] Archive-contained resources.
- [x] Missing dependency detection.
- [x] Dependency navigation.
- [x] Reverse reference inspection where practical.
- [x] Changed dependency reporting.
- [x] Broken reference detection.
- [x] Dependency comparison.
- [x] Which textures a model uses.
- [ ] Which material uses a changed texture.
- [ ] Which scenes reference an asset.
- [x] Which dependencies changed between revisions.
- [ ] Which references became invalid after a rename.
- [ ] Which assets are missing locally.
- [x] Directory traversal.
- [x] Absolute path escapes.
- [ ] Symlink escapes.
- [ ] Unauthorized file access.
- [x] Arbitrary URL fetching.
- [x] Dependency cycles.
- [x] Excessive recursion.
- [x] Excessive dependency counts.

## Thumbnail gallery and file list improvements
- [x] Existing list view.
- [x] Compact list.
- [x] Thumbnail grid.
- [x] Large preview gallery.
- [x] Images use actual image content.
- [x] Models use a rendered thumbnail.
- [x] Materials use a preview sphere.
- [x] Audio uses a waveform.
- [x] Video uses a representative poster frame.
- [ ] Documents use a first-page preview.
- [x] Aseprite uses a representative frame.
- [x] Fonts use sample text.
- [x] Tilemaps use an overview.
- [x] Palettes use swatches.
- [x] Archives use appropriate content indicators.
- [x] Added.
- [x] Modified.
- [x] Deleted.
- [x] Renamed.
- [x] Staged.
- [x] Unstaged.
- [ ] Git LFS.
- [ ] Missing dependency.
- [x] Unavailable preview.
- [x] Adjustable thumbnail size.
- [x] Efficient virtualized scrolling.
- [x] Keyboard navigation.
- [x] Existing file selection behavior.
- [ ] Existing staging interactions.
- [ ] Existing context menus.
- [x] Relevant file filters.
- [x] Search.
- [ ] Sorting by name, type, status and size where useful.

## Visual asset history
- [x] View a file's revisions as a timeline.
- [x] Browse revision thumbnails.
- [x] See commit messages.
- [x] See author and date information.
- [x] Follow file renames.
- [x] Select any two revisions.
- [x] Compare arbitrary historical versions.
- [x] Move to previous and next revisions.
- [x] Inspect asset statistics over time.
- [x] View file size evolution.
- [x] Play through revisions as a slideshow.
- [ ] Navigate to the corresponding commit.
- [x] Copy commit SHA.
- [ ] Open an existing reviewed restoration workflow.
- [x] Save a historical copy explicitly where appropriate.

## Asset-aware commit summaries
- [x] Added, modified and deleted assets.
- [x] File types.
- [ ] Total file sizes.
- [x] Model vertices.
- [x] Model triangles.
- [x] Materials.
- [x] Meshes.
- [x] Textures.
- [x] Texture dimensions.
- [x] Estimated GPU memory.
- [x] Animation counts.
- [x] Audio duration.
- [x] Video duration.
- [x] Document pages.
- [x] Spreadsheet rows.
- [x] Localization coverage.
- [x] Dependencies.
- [x] Missing asset references.
- [x] Estimates.
- [x] Partial results.
- [x] Unavailable files.
- [x] Unavailable LFS objects.
- [x] Unsupported formats.

## Settings and customization
- [ ] General.
- [x] Images and pixel art.
- [x] 3D and materials.
- [x] Animation.
- [x] Audio.
- [x] Video.
- [x] Documents.
- [x] Data.
- [x] Git LFS.
- [x] Performance.
- [x] Cache.
- [x] Optional components.
- [x] Default comparison mode.
- [x] Synchronize views by default.
- [x] Preferred preview layout.
- [x] Thumbnail size.
- [x] Pixel-perfect image rendering.
- [x] Default background.
- [x] Default 3D rendering mode.
- [x] Initial camera orientation.
- [x] Default lighting environment.
- [x] Grid visibility.
- [x] Wireframe visibility.
- [x] Animation looping.
- [x] Animation autoplay preference.
- [x] Audio volume.
- [x] Video playback preferences.
- [x] Preferred data presentation.
- [x] Maximum preview size.
- [ ] Maximum decoded memory.
- [x] Cache size.
- [ ] Hardware acceleration.
- [ ] Background analysis.
- [x] Thumbnail generation.
- [x] Git LFS retrieval policy.
- [x] Offline behavior.
- [x] Reduced motion.
- [x] Optional viewer availability.
- [x] Application preferences.
- [x] Session state.
- [x] Per-viewer state.
- [x] Per-file temporary adjustments.

## Performance and resource management
- [x] Git blob reading.
- [ ] LFS retrieval.
- [x] File decoding.
- [x] Image conversion.
- [x] Model parsing.
- [x] Mesh processing.
- [x] Texture decompression.
- [x] Audio decoding.
- [x] Video decoding.
- [x] Thumbnail creation.
- [x] Document rendering.
- [x] Structured comparison.
- [x] Database inspection.
- [x] Archive inspection.
- [x] Dependency analysis.
- [x] Hash calculation.
- [ ] Difference computation.
- [x] Request prioritization.
- [x] Cancellation.
- [x] Stale request rejection.
- [ ] Generation IDs.
- [ ] Progressive rendering.
- [x] Lazy initialization.
- [ ] Incremental loading.
- [x] Bounded queues.
- [ ] Memory budgets.
- [ ] GPU memory budgets.
- [x] Cache eviction.
- [ ] Background task throttling.
- [ ] Efficient repaint scheduling.
- [x] Virtualized lists.
- [x] Progressive thumbnail generation.
- [x] Reuse of decoded content.
- [ ] Blocking Git operations during rendering.
- [ ] Unbounded thread creation.
- [ ] Unbounded memory allocation.
- [ ] Re-decoding files every frame.
- [ ] Recreating textures every frame.
- [ ] Reading complete large files unnecessarily.
- [ ] Repeated full repository scans.
- [ ] Excessive repainting while idle.
- [ ] Continuing expensive hidden previews.
- [ ] Retaining unused GPU resources.
- [ ] Large unnecessary copies.
- [ ] Loading all historical revisions simultaneously.

### Caching
- [x] Thumbnails.
- [x] Metadata.
- [x] Waveforms.
- [x] Decoded previews.
- [ ] Derived comparison results.
- [x] Model processing results.
- [ ] Dependency indexes.
- [x] Document page previews.
- [ ] Video poster frames.
- [ ] Git object ID.
- [ ] LFS object ID.
- [x] Working tree content identity.
- [ ] Dependency identity.
- [ ] Viewer version.
- [ ] Decoder version.
- [ ] Rendering settings.
- [x] Requested resolution.

## Security and untrusted content
- [ ] Malformed files.
- [x] Invalid dimensions.
- [ ] Integer overflows.
- [ ] Excessive allocations.
- [ ] Decompression bombs.
- [ ] Archive bombs.
- [ ] Recursive resource references.
- [x] Path traversal.
- [x] Symlink escapes.
- [x] Invalid offsets.
- [ ] Parser failures.
- [ ] GPU resource exhaustion.
- [x] Excessive mesh complexity.
- [x] Excessive animation frames.
- [ ] Malicious fonts.
- [ ] Malicious document contents.
- [x] Network resource loading.
- [x] Embedded scripts.
- [ ] Executable metadata.
- [x] Malicious archive paths.
- [ ] Unsafe serialization formats.
- [x] Repository scripts.
- [x] Macros.
- [ ] Git hooks.
- [x] Notebook cells.
- [x] Embedded JavaScript.
- [x] Arbitrary shaders.
- [x] Game engine code.
- [x] Python pickle payloads.
- [x] Executables.
- [x] Package lifecycle scripts.
- [x] External commands specified by repository content.
- [x] G-code commands.
- [x] SQL scripts.
- [x] Document actions.
- [ ] Restricted access.
- [ ] Bounded resources.
- [ ] Timeouts.
- [ ] Controlled arguments.
- [ ] Safe temporary files.
- [ ] Cancellation.
- [ ] Crash recovery.
- [ ] Appropriate lifecycle management.

## Cross-platform behavior and optional components
- [ ] Windows.
- [ ] macOS.
- [ ] Linux.
- [ ] Platform availability.
- [ ] Maintenance status.
- [ ] Build reliability.
- [ ] Security.
- [ ] License compatibility.
- [ ] Binary size.
- [ ] Runtime dependencies.
- [ ] Offline support.
- [ ] Hardware acceleration.
- [ ] Packaging complexity.
- [ ] Redistribution rights.

### Optional viewer components
- [ ] Advanced video codecs.
- [ ] Advanced CAD.
- [ ] Specialized document rendering.
- [ ] Native 3D project formats.
- [ ] Scientific datasets.
- [ ] Professional image formats.
- [ ] Advanced engine asset formats.
- [ ] Specialized audio formats.
- [ ] Advanced geographic formats.
- [ ] Heavy thumbnail generation backends.
- [x] What the component provides.
- [x] Whether it is available.
- [x] Which formats require it.
- [x] Approximate size where known.
- [x] System requirements.
- [x] Installation or configuration options.
- [ ] Relevant licensing considerations.
- [x] How to disable or remove it.

## Licensing and distribution
- [ ] FFmpeg and video decoding libraries.
- [ ] Codec licensing.
- [ ] CAD libraries.
- [ ] PDF rendering libraries.
- [ ] Office document libraries.
- [ ] FBX support.
- [ ] Blender interoperability.
- [ ] Substance formats.
- [ ] Proprietary game engine formats.
- [ ] Spine runtimes.
- [ ] Font libraries.
- [ ] Geographic data.
- [ ] Bundled environments and HDRIs.
- [ ] Icons.
- [ ] Example assets.
- [ ] Third-party native binaries.
- [ ] Cargo.toml.
- [ ] Cargo.lock.
- [ ] Required third-party notices.
- [ ] License documentation.
- [ ] Build scripts.
- [ ] Platform packaging.
- [ ] CI workflows.
- [ ] Release checks.

## Testing and quality assurance

### Unit tests
- [x] Format detection.
- [x] Ambiguous file extensions.
- [x] Git LFS pointers.
- [x] Metadata extraction.
- [x] Revision resolution.
- [x] Dependency resolution.
- [x] Cache keys.
- [x] Cache invalidation.
- [x] Resource budgets.
- [x] Cancellation.
- [x] Stale results.
- [x] Unsupported files.
- [x] Malformed files.
- [x] Comparison algorithms.
- [x] Viewer capability selection.
- [x] Settings migration.
- [x] Playback state.
- [x] Thumbnail handling.

### Git integration tests
- [x] Added files.
- [x] Deleted files.
- [x] Modified files.
- [x] Renamed files.
- [x] Staged changes.
- [x] Unstaged changes.
- [x] Untracked files.
- [x] Partially staged files.
- [x] Dirty worktrees.
- [x] Diverged branches.
- [x] Initial commits.
- [x] Merge commits.
- [x] Historical dependencies.
- [x] Missing dependencies.
- [x] Linked worktrees.
- [x] LFS pointers.
- [x] Locally available LFS objects.
- [x] Unavailable LFS objects.
- [x] Large binary files.
- [x] Unicode filenames.
- [x] Spaces in filenames.
- [x] Paths containing shell-sensitive characters.
- [ ] Symbolic links.
- [x] Files changing during preview.

### Format-specific regression tests
- [x] Transparent PNG differences.
- [x] Images with different dimensions.
- [x] Animated image timing.
- [x] Aseprite layers and tags.
- [ ] Model mesh counts.
- [x] Models with reordered vertices.
- [x] Historical glTF external resources.
- [ ] Missing material textures.
- [x] Texture channel selection.
- [x] Audio duration.
- [x] Waveform generation.
- [x] Differing sample rates.
- [x] Video seeking.
- [x] Different video frame rates.
- [x] PDF page changes.
- [x] Structured JSON comparison.
- [x] CSV key matching.
- [x] Spreadsheet formulas.
- [x] Database schema changes.
- [ ] Font glyph differences.
- [x] Localization placeholders.
- [x] Archive entry differences.
- [x] Binary insertion detection.
- [ ] Notebook output differences.

### Robustness tests
- [x] Truncated files.
- [x] Corrupt headers.
- [x] Excessive dimensions.
- [x] Excessive metadata.
- [x] Invalid offsets.
- [x] Malformed containers.
- [x] Cyclic dependencies.
- [x] Unsafe relative paths.
- [x] Invalid Unicode.
- [ ] Missing codecs.
- [ ] Missing optional components.
- [ ] GPU initialization failure.
- [ ] Audio device unavailability.
- [x] Decoder failure.
- [ ] Cache corruption.
- [x] Resource limits.

### Performance testing
- [ ] Time to first preview.
- [ ] Thumbnail generation time.
- [ ] Memory usage.
- [ ] GPU resource usage where measurable.
- [ ] Idle CPU usage.
- [ ] Large file responsiveness.
- [ ] Rapid selection behavior.
- [ ] Comparison performance.
- [ ] Cache effectiveness.
- [ ] Application startup impact.
- [x] Release binary size.
- [ ] Packaging size.

### UI inspection
- [ ] Changes.
- [ ] History.
- [ ] Expanded preview.
- [ ] Narrow windows.
- [ ] Wide windows.
- [ ] Light theme.
- [ ] Dark theme.
- [ ] Custom themes.
- [ ] High-DPI behavior.
- [ ] Long paths.
- [ ] Long filenames.
- [ ] Empty states.
- [ ] Loading states.
- [ ] Error states.
- [ ] Added and deleted files.
- [ ] Missing resources.
- [ ] Different comparison modes.
- [ ] Every major viewer category.
- [ ] Toolbar overflow.
- [ ] Keyboard navigation.
- [ ] Playback controls.
- [ ] Thumbnail gallery.
- [ ] Optional component states.
- [ ] Clipping.
- [ ] Overlapping controls.
- [ ] Unreadable text.
- [ ] Inconsistent spacing.
- [ ] Poor contrast.
- [ ] Incorrect alignment.
- [ ] Unexpected resizing.
- [ ] Unnecessary scrollbars.
- [ ] Confusing controls.
- [ ] Unresponsive interactions.
- [ ] Broken focus behavior.

### Required project checks

## Documentation
- [x] README.md.
- [x] docs/user-guide.md.
- [x] Relevant architecture documentation.
- [x] Optional component documentation.
- [x] File format support documentation.
- [x] Security considerations.
- [x] Performance settings.
- [x] Git LFS behavior.
- [x] Keyboard shortcuts.
- [x] Asset history.
- [x] Thumbnail gallery.
- [x] Known limitations.
- [x] Build instructions.
- [x] Platform requirements.
- [x] Third-party licensing information.
- [ ] Full native support.
- [x] Partial native support.
- [x] Embedded thumbnail support.
- [x] Composite preview support.
- [x] Metadata-only support.
- [x] Optional component support.
- [x] Platform-dependent support.
- [x] Unsupported functionality.
- [x] Experimental functionality.
