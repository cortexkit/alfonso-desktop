# The app icon's colors

The pictures on the App icon row in Settings, one for each color that can stand
behind Alfonso, and `colors.json`, the list of the colors in their order.
Automatic has no picture of its own: the app draws it from `butter.png` and
`night.png`, the two colors `colors.json` names for it.

They come from version 1.2 of the logo files by CortexKit's design work, December
2026. `colors.json` is that set's `alfonso/app-icon/colors/colors.json`, byte for
byte. Each `<id>.png` is made from the same folder's `<id>/preview-256.png`: 88
pixels, two for each of a tile's 44 points, so the whole set stays small in the
program. The even grounds keep 64 colors, which holds the ground's color exactly;
the three gradients keep all of theirs. The real icons are not made from these.
The source files aren't in this repository.

`SHA256SUMS` has the checksums of the files here. Those of the previews they were
made from:

```text
30069774ac008c75201edeb3f2178fa5cc77f1a7278f7315a7063aba4bf2bef4  black/preview-256.png
62bf9dabe580c8d37c52953845124ffea273ba922e894c6cfcf982666fdbe445  butter/preview-256.png
718a6b2ed561b8fb3a949a7196c777d936a6f69f194a42836154abd1d38892cb  coral/preview-256.png
d34f64feee62d2dff9f9af434c02847049b38c89a040a02e32d1345e0c121bfe  cream/preview-256.png
9f7d1c1b05fe631109120e56623331ae89e3f6a1d87b7c717f89d9a44bc00ea2  dawn/preview-256.png
69aff5b2e62c734521f372d8dde5f71722ebd4703ec97a45847b0751ebd043fd  grey/preview-256.png
3f54dfea67859c35cd669de8f3f0153e06d93c2c323729b1555c8b3f306df38d  lagoon/preview-256.png
77e726e8606c23bde02fc545682d61addec3c2be94b8c2377c45980369187c10  lilac/preview-256.png
de2233100346262961ddc0be9de2102ae18eeeeb4ef644374d86f910044fdd69  lime/preview-256.png
fe3c2acbd0bf625e0f01a90c848150e15787822b0611cffd2f92565790be68c0  mint/preview-256.png
f30c1caec471f9a839b963ebe09b192835fcb15d93914186380465fa32751abd  night/preview-256.png
964284ed44c0ddcbbc598f51693cd9a820189aa4dba8965653265cd3c50c7c91  peach/preview-256.png
15f35c5105e4000c8823a52d5b93b7886de0c2471f0986fd0b8f4a63130b134a  pink/preview-256.png
1c6e8605c09c98c0930198c77591e52650bd6c0a02fd1a911e63dad0ae99bcf2  plum/preview-256.png
c3922425669024a46bd9a9cf95fa1a54cbc5f850a8f7d6c988fe00a8e889b8c3  sand/preview-256.png
8adb626c204310aa4f1c5af9908dc50ab982f5af09f462435941e511d7cfd891  sky/preview-256.png
781f3f15defee775643b8c4a25fb0cfec37621ff40655830f872cd139f07c85a  sunrise/preview-256.png
e247f6bc87409b014b203e3da134ad721868f84120d03b2f7b7cca4ba866be96  yellow/preview-256.png
```
