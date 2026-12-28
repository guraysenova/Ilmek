# Ilmek asset viewer additions

These notices cover the additional Rust dependencies for the experimental asset readers. They supplement the application license and eframe notices.

## Brotli decoding

brotli-decompressor 6.4.2, alloc-no-stdlib 3.0.0 and alloc-stdlib 0.3.0 use BSD-3-Clause.

Copyright (c) 2016 Dropbox, Inc.
All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

## Bidirectional text

unicode-bidi 0.3.18

This project is copyright 2015, The Servo Project Developers (given in the
file AUTHORS).

Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
http://www.apache.org/licenses/LICENSE-2.0> or the MIT license <LICENSE-MIT or
http://opensource.org/licenses/MIT>, at your option. All files in the project
carrying such notice may not be copied, modified, or distributed except
according to those terms.

Copyright (c) 2015 The Rust Project Developers

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

## Optional audio builds

opus-decoder 0.1.1 declares MIT OR Apache-2.0. See the accompanying LICENSE-APACHE for the Apache license. The project credits libopus (BSD-3-Clause) for the algorithms it ports. See https://gitlab.xiph.org/xiph/opus/-/blob/master/COPYING for upstream credits.

## Optional LAZ point clouds

laz 0.14.0 is distributed under Apache-2.0. The license text accompanies this distribution in LICENSE-APACHE.

--------------------------------------------------------------------------

Copyright [2023] [Thomas Montaigu]

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.

--------------------------------------------------------------------------

  PROGRAMMERS:

  martin@rapidlasso.com (For the original c++ LASzip)
  thomas.montaigu@laposte.net (Rust port)

--------------------------------------------------------------------------

  COPYRIGHT:
  (c) 2019 - 2023, Thomas Montaigu
  (c) 2007-2015, martin isenburg, rapidlasso - fast tools to catch reality

--------------------------------------------------------------------------

## USD crate decompression

lz4_flex 1.0.0

The MIT License (MIT)

Copyright (c) 2020 Pascal Seitz

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Optional video builds

theora-rs 0.1.0 is available under the Mozilla Public License 2.0. The unmodified source is available at https://crates.io/crates/theora-rs/0.1.0 and the license at https://www.mozilla.org/MPL/2.0/.

mpeg2 0.1.0

MIT License

Copyright (c) 2026 Streetblock

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Unix file access

rustix 1.1.6 (MIT)

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

## Additional Mozilla Public License sources

The following unmodified Rust crates are available under [MPL 2.0](https://www.mozilla.org/MPL/2.0/). Each link identifies the corresponding source package. The Symphonia crates are used only when audio output is enabled.

- [option-ext 0.2.0](https://crates.io/crates/option-ext/0.2.0)
- [symphonia 0.5.5](https://crates.io/crates/symphonia/0.5.5)
- [symphonia-bundle-flac 0.5.5](https://crates.io/crates/symphonia-bundle-flac/0.5.5)
- [symphonia-bundle-mp3 0.5.5](https://crates.io/crates/symphonia-bundle-mp3/0.5.5)
- [symphonia-codec-aac 0.5.5](https://crates.io/crates/symphonia-codec-aac/0.5.5)
- [symphonia-codec-adpcm 0.5.5](https://crates.io/crates/symphonia-codec-adpcm/0.5.5)
- [symphonia-codec-pcm 0.5.5](https://crates.io/crates/symphonia-codec-pcm/0.5.5)
- [symphonia-codec-vorbis 0.5.5](https://crates.io/crates/symphonia-codec-vorbis/0.5.5)
- [symphonia-core 0.5.5](https://crates.io/crates/symphonia-core/0.5.5)
- [symphonia-format-isomp4 0.5.5](https://crates.io/crates/symphonia-format-isomp4/0.5.5)
- [symphonia-format-mkv 0.5.5](https://crates.io/crates/symphonia-format-mkv/0.5.5)
- [symphonia-format-ogg 0.5.5](https://crates.io/crates/symphonia-format-ogg/0.5.5)
- [symphonia-format-riff 0.5.5](https://crates.io/crates/symphonia-format-riff/0.5.5)
- [symphonia-metadata 0.5.5](https://crates.io/crates/symphonia-metadata/0.5.5)
- [symphonia-utils-xiph 0.5.5](https://crates.io/crates/symphonia-utils-xiph/0.5.5)

## Native accessibility

The following packages support the AccessKit platform adapters. The set linked into the application depends on the target. The Apache License 2.0 accompanies the application in LICENSE-APACHE.

- [accesskit 0.17.1](https://crates.io/crates/accesskit/0.17.1) — MIT OR Apache-2.0
- [accesskit_atspi_common 0.10.1](https://crates.io/crates/accesskit_atspi_common/0.10.1) — MIT OR Apache-2.0
- [accesskit_consumer 0.26.0](https://crates.io/crates/accesskit_consumer/0.26.0) — MIT OR Apache-2.0
- [accesskit_macos 0.18.1](https://crates.io/crates/accesskit_macos/0.18.1) — MIT OR Apache-2.0
- [accesskit_unix 0.13.1](https://crates.io/crates/accesskit_unix/0.13.1) — MIT OR Apache-2.0
- [accesskit_windows 0.24.1](https://crates.io/crates/accesskit_windows/0.24.1) — MIT OR Apache-2.0
- [accesskit_winit 0.23.1](https://crates.io/crates/accesskit_winit/0.23.1) — Apache-2.0
- [atspi 0.22.0](https://crates.io/crates/atspi/0.22.0) — Apache-2.0 OR MIT
- [atspi-common 0.6.0](https://crates.io/crates/atspi-common/0.6.0) — Apache-2.0 OR MIT
- [atspi-connection 0.6.0](https://crates.io/crates/atspi-connection/0.6.0) — Apache-2.0 OR MIT
- [atspi-proxies 0.6.0](https://crates.io/crates/atspi-proxies/0.6.0) — Apache-2.0 OR MIT
- [futures-sink 0.3.34](https://crates.io/crates/futures-sink/0.3.34) — MIT OR Apache-2.0
- [getrandom 0.2.17](https://crates.io/crates/getrandom/0.2.17) — MIT OR Apache-2.0
- [immutable-chunkmap 2.1.8](https://crates.io/crates/immutable-chunkmap/2.1.8) — Apache-2.0 OR MIT
- [nix 0.29.0](https://crates.io/crates/nix/0.29.0) — MIT
- [quick-xml 0.30.0](https://crates.io/crates/quick-xml/0.30.0) — MIT
- [rand 0.8.8](https://crates.io/crates/rand/0.8.8) — MIT OR Apache-2.0
- [rand_chacha 0.3.1](https://crates.io/crates/rand_chacha/0.3.1) — MIT OR Apache-2.0
- [rand_core 0.6.4](https://crates.io/crates/rand_core/0.6.4) — MIT OR Apache-2.0
- [sha1 0.10.7](https://crates.io/crates/sha1/0.10.7) — MIT OR Apache-2.0
- [xdg-home 1.3.0](https://crates.io/crates/xdg-home/1.3.0) — MIT
- [zbus 4.4.0](https://crates.io/crates/zbus/4.4.0) — MIT
- [zbus-lockstep 0.4.4](https://crates.io/crates/zbus-lockstep/0.4.4) — MIT
- [zbus-lockstep-macros 0.4.4](https://crates.io/crates/zbus-lockstep-macros/0.4.4) — MIT
- [zbus_macros 4.4.0](https://crates.io/crates/zbus_macros/4.4.0) — MIT
- [zbus_names 3.0.0](https://crates.io/crates/zbus_names/3.0.0) — MIT
- [zbus_xml 4.0.0](https://crates.io/crates/zbus_xml/4.0.0) — MIT
- [zvariant 4.2.0](https://crates.io/crates/zvariant/4.2.0) — MIT
- [zvariant_derive 4.2.0](https://crates.io/crates/zvariant_derive/4.2.0) — MIT
- [zvariant_utils 2.1.0](https://crates.io/crates/zvariant_utils/2.1.0) — MIT

### nix

The MIT License (MIT)

Copyright (c) 2015 Carl Lerche + nix-rust Authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.

### quick-xml

The MIT License (MIT)

Copyright (c) 2016 Johann Tuffe

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:


The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.


THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.

### xdg-home, zbus-lockstep, zbus-lockstep-macros, zbus_names, zvariant_utils

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

### zbus, zbus_macros, zbus_xml, zvariant, zvariant_derive

Copyright (c) 2024 Zeeshan Ali Khan & zbus contributors

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

## Delimited tables

csv 1.4.0 and csv-core 0.1.13 (MIT)

The MIT License (MIT)

Copyright (c) 2015 Andrew Gallant

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.

## YAML deserialization

serde-saphyr 3.2.0, granit-parser 3.1.1, annotate-snippets 0.12.18,
anstyle 1.0.15, encoding_rs_io 0.1.8 and [unicode-width 0.2.3](https://crates.io/crates/unicode-width/0.2.3) declare
MIT OR Apache-2.0. The viewer enables deserialization only.
