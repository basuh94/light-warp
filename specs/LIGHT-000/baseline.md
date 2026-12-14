# Medidas de referencia (upstream sin modificar)

- Equipo: i5-12400F (12 hilos), 32 GB de RAM, RTX 3070, Windows 11 Pro 26300.
- Build: `cargo build --release -j 4 --bin warp-oss --features gui`, con `debug=0` en el crate `warp`. Commit `0356d03b`.
- Ejecutable: `warp-oss.exe`, de 339 MB.
- Compilación: 25 min las dependencias y 13,5 min el crate `warp`. Con el paralelismo por defecto (12) y debuginfo, rustc se queda sin memoria compilando `warp` (32 GB).

| Escenario | WS medio | WS máx. | Privada máx. | CPU media | CPU máx. | Procesos | Hilos | Fecha |
|---|---|---|---|---|---|---|---|---|
| Ventana hasta visible | | | | | | | | 0,67 s |
| Reposo, 1 ventana recién abierta, 5 min | 1.227 MB | 1.232 MB | 977 MB | 0,11 % | 4,2 % | 4 | 83 | 2026-11-19 |

## Desglose de memoria con VMMap (pantalla de bienvenida)

Fichero: `measurements/vmmap-bienvenida.csv`

| Tipo | WS total | WS privado | Qué es |
|---|---|---|---|
| Heap | 627 MB | 627 MB | Reservas de memoria de Rust |
| Mapped File | 304 MB | 0 (compartible) | ~300 MB son ficheros de `C:\Windows\Fonts` mapeados: CJK, emoji… |
| Private Data | 167 MB | 166 MB | VirtualAlloc: driver de la GPU, buffers |
| Image | 148 MB | 7 MB | El exe y las DLL |
| **Total** | **1.255 MB** | **802 MB** | |

Causas que ya he localizado en el código:
1. `app/src/lib.rs:2139`: `search_for_settings_to_import` se ejecuta en **cada arranque** y llama a `all_system_fonts`, que carga **todas** las fuentes del sistema. En este equipo son 455 ficheros y unos 593 MB. En Windows solo hay un importador (Alacritty), y además está desactivado por el flag `AlacrittySettingsImport`. Es candidata a explicar la mayor parte de los 627 MB de heap.
2. `crates/warpui_core/src/core/app.rs:873`: `prewarm_svg_font_db` hace `fontdb.load_system_fonts()` al arrancar, que mapea todas las fuentes del sistema para renderizar SVG. Explica los ~300 MB de Mapped File.

## Rama `light/fonts-startup` (2026-11-19)

| Escenario | WS medio | Privada máx. | CPU media | Heap WS | Mapped WS |
|---|---|---|---|---|---|
| Upstream, reposo 5 min | 1.227 MB | 977 MB | 0,11 % | 627 MB | 304 MB |
| Con los dos cambios, reposo 5 min | **920 MB** | 962 MB | 0,25 % | 621 MB | **2 MB** |

- Quitar la precarga de fuentes para SVG funciona: el Mapped File pasa de 304 a 2 MB y el WS total baja unos 307 MB (−25 %).
- Saltar la importación de configuración **no cambia el heap**. Esos ~620 MB no vienen de ahí; hace falta un perfilador de heap para saber de dónde salen.

## Perfil de heap con dhat (`--features dhat_heap_profiling`)

Heap en el pico: 583 MB. De ellos, **572 MB (98 %)** salen de `AgentOnboardingView::preload_onboarding_images`. Esa función decodifica a RGBA unas 45 capturas PNG de onboarding, de hasta 1920×2388 píxeles, al iniciar la bienvenida, y las deja en la caché de assets.

| Escenario | WS medio | Privada máx. | CPU media |
|---|---|---|---|
| Upstream, bienvenida | 1.227 MB | 977 MB | 0,11 % |
| Sin precarga de fuentes | 920 MB | 962 MB | 0,25 % |
| **Sin precarga de fuentes ni de imágenes de onboarding** | **283 MB** | **389 MB** | 0,23 % |

Total: **−77 % de WS y −60 % de memoria privada** en la pantalla de bienvenida.

En el reposo, el proceso principal ocupaba 1.197 MB de WS y 967 MB de memoria privada. El segundo `warp-oss` (terminal server) ocupaba 13,5 MB, y había además 2 `conhost`. No aparece ningún proceso de shell en el árbol.

## Terminal en reposo (2026-11-20)

Medido con la bienvenida ya completada: una pestaña de PowerShell en reposo durante 5 min.

### Perfil de heap con dhat

Heap en el pico: 147 MB. Al cerrar: 27 MB.

| Sitio | MB en el pico | Causa |
|---|---|---|
| `piper::pipe` vía `async_process::Child::output` | **96** | En Windows, `async-process` lee stdout y stderr con `blocking::Unblock`, que crea un pipe de **8 MB por flujo**. Ocurre en cada comando en segundo plano: historial (`read_history_contents`), prompt (`context_chips`), `load_deferred_name_set`… |
| `tantivy::IndexWriter::recreate_document_channel` | 23 | Cola del índice de búsqueda; se recrea en cada commit. Pendiente. |
| Resto | ~28 | Fuentes, menús, expresiones regulares… |

Arreglo: `command::r#async::Command::spawn_for_output()` y `output()` leen la salida en Windows con `std::io::pipe` y un hilo bloqueante, sin el buffer de 8 MB. `LocalCommandExecutor` usa `spawn_for_output()`.

### Resultado

| Escenario | WS árbol | Proceso principal: WS | Proceso principal: privada | Heap WS (VMMap) | CPU media |
|---|---|---|---|---|---|
| Antes (`9c431ed3`) | 697 MB | 486 MB | 561 MB | 212 MB | 0,03 % |
| **Con el arreglo de pipes** | **510 MB** | **317 MB** | **417 MB** | **64 MB** | 0,40 % |

- El PowerShell que corre dentro ocupa 150 MB de WS en ambos casos; no es memoria de Warp.
- La CPU media sube un poco (0,40 %), pero sigue siendo despreciable. Habrá que vigilarla en la prueba larga.

Nota sobre los tests: el sandbox de Claude Code ejecuta los comandos dentro de un Job Object que no permite `CREATE_BREAKAWAY_FROM_JOB`. Por eso `Command::new` falla con «Acceso denegado» y los tests de procesos de `command` hay que lanzarlos fuera del job, por ejemplo con `Win32_Process.Create` vía WMI. Así pasan los 8.

## Fuga: las pestañas cerradas no se liberaban (2026-11-20 / 2026-11-23)

Síntoma: cada 30 s, Warp lanzaba ráfagas de 20–30 procesos (`powershell.exe -c "git symbolic-ref…"` y `git diff --shortstat`), con picos de más de 1 GB. Eran los chips de git del prompt (`GIT_REFRESH_CONFIG`, `app/src/context_chips/mod.rs`). Había **una copia por cada pestaña cerrada en la sesión**: tras abrir y cerrar 3 pestañas, las copias pasaron de 10 a 14, y siguieron así más de 4 min después de cerrar (el margen del "deshacer cierre" es de 60 s).

Diagnóstico: `LIGHT_WARP_ENTITY_DUMP=<fichero>` escribe cada 10 s el número de modelos y vistas vivos por tipo (`AppContext::maybe_dump_entity_counts`). Tras cerrar 3 pestañas, las vistas se liberaban, pero quedaban 3 copias de 10 modelos por terminal: `Sessions`, `CurrentPrompt`, `PromptType`, `InputBufferModel`…

Causa: WarpUI guarda cada suscripción u observación en la lista del emisor. Al morir el suscriptor, su callback solo se descartaba la siguiente vez que el emisor emitía. Con emisores singleton que casi nunca emiten, los callbacks (y los `ModelHandle` que capturan) vivían para siempre.

Arreglo: `remove_dropped_items` purga de todas las listas las suscripciones y observaciones de los modelos y vistas liberados. Test: `test_dropping_subscribers_releases_handles_captured_by_their_callbacks` (falla sin el arreglo).

Resultado tras abrir y cerrar 3 pestañas:

| | Antes | Después |
|---|---|---|
| Tipos de modelo retenidos por cada pestaña cerrada | 10 | 4 |
| `CurrentPrompt` (sondeo de git cada 30 s) | retenido | liberado |

Pendiente: siguen retenidos `BlocklistAIContextModel` → `ConversationSelection` → `AgentViewController` → `EphemeralMessageModel` (1 de cada por pestaña). No es un ciclo directo entre ellos; falta encontrar qué retiene `BlocklistAIContextModel`.

## Chips de git: sin sondeo en sesiones locales fuera de un repo (2026-11-23)

Dentro de un repo, los chips de git de una sesión local se alimentan de `GitRepoStatusModel` (vigilante de ficheros, sin procesos). Fuera de un repo no hay vigilante, y los chips recurrían a la alternativa por shell: cada 30 s y por pestaña, `powershell.exe -c "git symbolic-ref…"` y `git diff --shortstat` (~150 MB de PowerShell cada uno) solo para volver a descubrir que no hay repo.

Arreglo (`CurrentPrompt::is_local_git_chip_outside_repo`): en sesiones locales sin vigilante, los chips de rama, estado y diff no ejecutan nada ni programan refrescos. Al salir de un repo se limpia también la rama. Las sesiones remotas mantienen la alternativa por shell.

Verificado: arrancando en `~`, 0 consultas de git en 2 min (antes ~2 PowerShell + 2 git cada 30 s por pestaña). Con `cd` a un repo el prompt muestra la rama y el diff, y al salir desaparecen.

## Sin conexión con los servidores de Warp (2026-11-23)

Inventario de red (`watch-net.ps1`: conexiones TCP del árbol de procesos, muestreadas cada 0,5 s desde el arranque):
- Antes del cambio, sin sesión iniciada: **0 conexiones externas** en 3 min. La versión OSS ya trae `telemetry_config`, `crash_reporting_config` y `autoupdate_config` a `None`. Los servidores de Warp (`app.warp.dev`, `rtc.app.warp.dev`, `sessions.app.warp.dev`, `oz.warp.dev`, Firebase en `*.googleapis.com`) solo se usan al iniciar sesión, usar la IA de Warp, compartir sesiones o usar Warp Drive.
- Cambio: `WarpServerConfig::offline()` y `OzConfig::offline()` apuntan todo a `127.0.0.1:9` (puerto cerrado, rechazo inmediato) y desactivan compartir sesiones. `warp-oss` los usa. El intercambio de tokens de Firebase, que tiene la URL de Google fija en el código, no se hace si no hay clave.
- Después: 0 conexiones externas en 4 min, interactuando con menús, ajustes y una consulta en lenguaje natural. CPU media 0,74 %, sin bloqueos.

Las demás direcciones fijas del código son enlaces que se abren en el navegador (documentación, soporte) o pertenecen a funciones de agentes en la nube o del entorno de pruebas interno de Warp, que esta versión no activa.

Nota: `cargo test -p warp_server_client` no enlaza en este equipo porque falta `sqlite3.lib`. Es un problema de entorno y no tiene que ver con este cambio.

## Fase 3: medidas tras quitar Sentry, autoupdate y experiments (2026-11-30)

Reposo, 1 pestaña de PowerShell, 5 min (`reposo-1-pestana-fase3_*.csv`):

| | 2026-11-20 (arreglo de pipes) | 2026-11-30 |
|---|---|---|
| WS árbol medio / máx. | 510 / 881 MB | 512 / 513 MB |
| Proceso principal: WS | 317 MB | 327 MB |
| CPU media / máx. | 0,58 % / 6,2 % | **0,08 % / 0,7 %** |

Quitar Sentry, autoupdate y experiments no cambia la RAM: offline no hacían nada. La CPU en reposo baja y desaparecen los picos (chips de git sin sondeo fuera de un repo).

## Fuga: el modelo de contexto de IA retenía el `TerminalModel` de cada pestaña cerrada (2026-11-30)

Rastreo con la feature `warpui_core/handle_tracing` (`LIGHT_WARP_TRACE_HANDLES=BlocklistAIContextModel`, informe en `<LIGHT_WARP_ENTITY_DUMP>.handles.txt`): tras abrir y cerrar 3 pestañas quedaban 3 `BlocklistAIContextModel` sobrantes, cada uno con una sola referencia viva, creada en `terminal_view_adaptor.rs` (`wire_up_terminal_view_session_sharing`).

Causa: una suscripción a nivel de app (sin suscriptor que muera) al `AgentViewController` capturaba el modelo de contexto con un handle fuerte. El modelo de contexto mantiene vivo al controlador a través de `ConversationSelection`, así que el ciclo no se rompía nunca, y con él quedaba vivo el `TerminalModel` completo de la pestaña. Arreglo: handle débil (también en el visor de sesiones compartidas). Test: `test_terminal_model_isnt_leaked_with_agent_view` (falla sin el arreglo).

| | Antes | Después |
|---|---|---|
| Pestañas abiertas y cerradas | 9 | 21 |
| Proceso principal al empezar (WS / privada) | 327 / 416 MB | 310 / 413 MB |
| Proceso principal tras cerrarlas | 390 / 490 MB | 342 / 450 MB |
| Retenido por pestaña cerrada | ~7–8 MB | ~1,5 MB |

Con 22 pestañas abiertas el árbol ocupaba 3,5 GB, de los que el proceso principal eran 443 MB: el resto son los PowerShell (~140 MB cada uno) y sus consolas.

## PowerShell de cada pestaña: intento descartado (2026-12-10)

Cada pestaña lanza un `powershell.exe` 5.1 de ~140 MB de WS (~118 MB privados). Uno sin Warp ocupa ~75 MB: la diferencia la añade el script de integración (`app/assets/bundled/bootstrap/pwsh.ps1`).

En pruebas aisladas (un PowerShell vacío ejecutando solo un trozo del script) parecían caros dos puntos: inspeccionar el módulo `PSDesiredStateConfiguration` con `Get-Command -Module` (+21 MB) y abrir los dos runspace pools de los generadores (+8 MB, que las sesiones locales no usan nunca). Quitar DSC de la lista y abrir los pools en el primer uso **no ahorra nada medible** al ejecutar el script completo: 122–127 MB frente a 126–127 MB, dentro del ruido entre tandas (hasta 15 MB). Cambios revertidos.

Tampoco influye el perfil del usuario (143 MB con y sin él). Recortar este coste exigiría rehacer la integración, no retoques puntuales.

## Proceso principal en reposo: dónde está la memoria (2026-12-13)

Perfil de heap con dhat (`--features dhat_heap_profiling`, volcado con "Write heap profile to disk" desde la paleta): el heap de Rust vivo en reposo son solo **36 MB**. El pico (81 MB) lo provoca abrir la paleta: tantivy reconstruye su índice con 3 hilos (~45 MB temporales que se liberan).

El resto se reparte así (desglose de regiones del proceso, 1 pestaña, reposo):

| | Residente |
|---|---|
| Privada de lectura/escritura (heap + memoria de drivers) | ~106 MB |
| Privada write-combined (buffers de GPU) | ~111 MB |
| Imagen de `warp-oss.exe` | ~56 MB |
| DLLs de drivers NVIDIA (D3D, compilador de shaders, Vulkan) | ~32 MB |

## Solo DX12 en Windows mientras no haga falta otro backend (2026-12-13)

wgpu creaba la instancia con todos los backends, así que el driver Vulkan de NVIDIA se cargaba solo para enumerar adaptadores aunque se acabara usando DX12. Ahora la instancia arranca solo con DX12 en Windows y se amplía a todos (`widen_wgpu_instance`) si DX12 no da un adaptador usable o el usuario prefiere otro backend en Configuración, que sigue ofreciendo Vulkan y OpenGL. `WGPU_BACKEND` y la recuperación tras fallo funcionan igual que antes.

Reposo, 1 pestaña, 45 s, 2 rondas (RTX 3070):

| | Antes (todos) | `WGPU_BACKEND=dx12` | Después (por defecto) |
|---|---|---|---|
| WS proceso principal | 313–320 MB | 268–269 MB | 267–269 MB |
| Privada | 411–415 MB | 367–368 MB | 368–369 MB |
| Hilos / módulos | 76 / 99 | 69 / 88 | 69 / 88 |

El ahorro viene de no cargar `nvoglv64.dll`/`nvrtum64.dll` (~13 MB de imagen) ni la memoria privada que reserva el driver Vulkan (~26 MB).

## Límite de descriptores de la GPU (2026-12-14)

La región write-combined de 64 MB era el montón de descriptores de DX12: wgpu lo dimensiona con el límite `max_non_sampler_bindings`, que por defecto pide un millón de descriptores (32 bytes cada uno en NVIDIA). Cada textura o grupo de uniformes usa uno, así que se pide 65.536.

Reposo, 1 pestaña, 45 s, 3 rondas válidas:

| | WS proceso principal | Privada | Hilos | Write-combined residente / reservada |
|---|---|---|---|---|
| Solo DX12 | 267–269 MB | 368–369 MB | 69 | 106 / 246 MB |
| **+ límite de 65.536 descriptores** | **254–256 MB** | **334 MB** | 67 | 77 / 218 MB |

Desde el arranque con todos los backends: −60 MB de WS y −80 MB de memoria privada.
