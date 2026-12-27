# ghostty-web (vendored)

[ghostty-web](https://github.com/coder/ghostty-web) runs Ghostty's terminal emulator
(libghostty-vt, compiled to WebAssembly) in the browser. Super Terminal's terminal view
uses it.

It's vendored because no published npm release yet has what the view needs: restoring
a terminal from a libghostty-vt snapshot (`new Terminal({ snapshot })`) on the official
libghostty-vt 1.1.0 build. The server (`crates/ghostty-vt-sys`) builds the same library
version. Snapshots only restore on the same version, so **bump both together**.
`scripts/check-ghostty-versions.mjs` checks this.

Built from `coder/ghostty-web@f027daf0840c4907efc66495dac9cc87b0ac159e` (main, 2026-12-25):

```sh
git clone https://github.com/coder/ghostty-web && cd ghostty-web && git checkout <commit>
# The pinned official WASM (ghostty-build.json: version, wasmSha256):
curl -fsSLo ghostty-vt.wasm https://release.files.ghostty.org/libghostty-vt/1.1.0/ghostty-vt-1.1.0-small.wasm
shasum -a 256 ghostty-vt.wasm   # 88a0576be140e0e2202b8308973f72dc4a218a0802f3223593fadcb816a2101b
npm install --ignore-scripts && npx vite build
cp dist/ghostty-web.js dist/index.d.ts dist/__vite-browser-external-*.js <here>/dist/
cp ghostty-vt.wasm LICENSE LICENSE-Ghostty <here>/
```

The WASM is embedded in `dist/ghostty-web.js`. `ghostty-vt.wasm` is kept to check the
version against.

Licences: MIT (`LICENSE`, ghostty-web; `LICENSE-Ghostty`, Ghostty).
