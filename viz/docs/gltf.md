# Static GLB mesh import

`viz_runtime::gltf::decode(&bytes)` reads a bounded GLB 2.0 file and returns indexed
positions, triangle indices, a palette index per triangle, and the asset JSON
metadata. `Mesh::place(&mut scene, matrix)` appends its triangles to a
`Scene::triangle` buffer using a row-major 3 by 4 affine placement matrix.
Palette colors are material indices modulo eight. Vertices are transformed
through the active scene's node tree, including both matrix and TRS node
transforms. The supplied placement matrix is applied afterward.

The importer accepts a single embedded GLB buffer, one JSON chunk followed by
an optional BIN chunk, indexed triangle primitives, float32 `POSITION` VEC3
accessors, and unsigned byte/short/int SCALAR index accessors. Accessors may
use buffer view offsets and byte strides, including interleaved positions.
Scene hierarchy and node transforms are applied to positions. It rejects
external buffers, unindexed primitives, sparse accessors, morph targets,
skins, animation, compression/extensions, non-triangle modes, non-float
positions, malformed bounds/lengths, and excessive input or geometry. Limits
are 16 MiB input, one million vertices and one million triangles.

The bundled self-authored abstract research aircraft has a coastal palette.
Run `python3 viz/examples/aircraft/generate.py` to regenerate its compact
GLB; the script uses only Python's standard library.

Format details: [Khronos glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html),
[GLB container specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#glb-file-format-specification),
and [Khronos node transform tutorial](https://github.khronos.org/glTF-Tutorials/gltfTutorial/gltfTutorial_004_ScenesNodes.html).
