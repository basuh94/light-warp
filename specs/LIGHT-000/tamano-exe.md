# Qué ocupa el exe de warp-oss

Medido el 27/11/2026 sobre `target/release/warp-oss.exe` (292 MB) con su PDB. Para cada crate se suman sus contribuciones de sección del PDB (`llvm-pdbutil dump --modules --section-contribs`) y se agrupan por el `.rlib` del que salen. Así se reproduce:

```sh
llvm-pdbutil dump --modules warp_oss.pdb > modules.txt
llvm-pdbutil dump --section-contribs warp_oss.pdb > contribs.txt
python specs/LIGHT-000/tools/bloat_by_crate.py modules.txt contribs.txt
```

Ojo: el código genérico se cuenta en el crate que lo instancia, así que `warp` incluye código monomorfizado de sus dependencias.

## Secciones del exe

| Sección | MB | Qué es |
|---|---|---|
| `.text` | 161,9 | Código máquina |
| `.rdata` | 136,1 | Datos de solo lectura: gramáticas, firmas de comandos, imágenes, cadenas |
| resto | 8,4 | `.pdata`, `.reloc`, `.data`, `.rsrc` |

## Por crate

| Crate | MB | Qué es | ¿Se puede recortar? |
|---|---|---|---|
| `warp` (la app) | 113,7 | Toda la app, con lo monomorfizado de sus dependencias | Sí, al quitar la nube (paso 3) |
| 37 gramáticas `arborium_*` | **53,6** | Resaltado de sintaxis tree-sitter del editor de código, una por lenguaje | **Sí: es el mayor ahorro fácil** |
| `warp_command_signatures` | **30,4** | Firmas de autocompletado de cientos de CLIs, embebidas (feature `embed-signatures`) | Sí: cargarlas de disco o comprimirlas |
| `warp_assets` | 13,4 | Imágenes y fuentes embebidas, ya sin las del onboarding | Poco más |
| `warp_graphql` + `warp_server_client` | 10,2 | Cliente de la API de Warp | Sí, al quitar la nube |
| `aws_*` | 6,2 | SDK de AWS (Bedrock) | Sí, si no se usa Bedrock |
| `ai` | 3,0 | | |
| `computer_use_mcp` | 2,7 | Uso del ordenador por el agente | Opcional |
| `naga`, `wgpu_core`, `wgpu_hal` | 5,8 | Render GPU | No |
| `tantivy` | 1,6 | Búsqueda | No |

## Gramáticas por tamaño

| Lenguaje | MB | Lenguaje | MB |
|---|---|---|---|
| sql | 9,7 | elixir | 1,6 |
| kotlin | 5,4 | tsx | 1,5 |
| cpp | 5,4 | typescript | 1,4 |
| objc | 5,3 | bash | 1,4 |
| c_sharp | 5,1 | php | 1,0 |
| scala | 4,1 | powershell | 0,9 |
| swift | 3,3 | c | 0,6 |
| ruby | 2,1 | python | 0,5 |
| rust | 2,0 | el resto (19) | < 0,5 cada una |

Se activan en la lista `arborium = { features = [...] }` del `Cargo.toml` raíz. Quitar un lenguaje deja el editor sin colores para ese lenguaje, pero no rompe nada más.

## Conclusiones

- Billing, pricing, experiments y autoupdate juntos son unas 5.500 líneas: menos de 1 MB.
- Lo que más pesa, después de la propia app, son las gramáticas (54 MB) y las firmas de comandos (30 MB). Elegir qué lenguajes se quedan es decisión de producto.
