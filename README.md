# EcoPanel

Panel para Windows 11 que alterna los planes **Economizador** y **Equilibrado**, y ajusta cuánto ahorra Economizador.

## ⚡ Función estrella: cambia de plan con el cargador
**Desconecta el cargador y EcoPanel activa Economizador. Vuelve a conectarlo y regresa a Equilibrado.** Sin abrir el Panel de control ni acordarte de nada.

Windows no permite alternar por sí solo entre esos dos planes según el cargador. EcoPanel sí, y aplica al momento los ajustes de ahorro que hayas elegido: turbo y límite del CPU, brillo, pantallas a 60 Hz y más.

También lo comprueba al iniciar Windows y al volver de la suspensión. Actívalo en **Más ajustes → Cambio automático**.

## También incluye
- **Medidor de batería propio**, que baja de forma continua aunque el porcentaje de Windows dé saltos.
- **NVMe sin límites**, para que los planes no ralenticen el SSD con batería.
- **Acceso junto a la tuerca** de Acciones rápidas (`Win + A`), con un icono que cambia según el plan.

## Cómo se abre
- Icono de la bandeja, junto al reloj. Con clic derecho, menú rápido.
- `Ctrl + Alt + B`.
- Botón junto a la tuerca de Acciones rápidas (`Win + A`). Usa `QuickSettingsEntrypointConfiguration.json`, un mecanismo de Windows para fabricantes sin documentación pública: una actualización podría quitarlo. Al añadirlo o quitarlo, EcoPanel reinicia solo el proceso de Windows que dibuja ese panel (`ShellHost`), que vuelve a abrirse solo.

El icono junto a la tuerca es verde en Economizador y azul en los demás planes. Windows solo relee la imagen al recargar el panel, así que EcoPanel lo recarga unos segundos después de cambiar de plan y nunca con `Win + A` abierto. Se desactiva en **Más ajustes → Icono según el plan**.

## Inicio con Windows
EcoPanel se abre con una tarea de inicio de sesión (`EcoPanel-<usuario>` en el Programador de tareas), sin esperar la cola de programas de inicio de Windows y con prioridad alta al arrancar. No es un servicio porque Windows no permite que los servicios muestren iconos ni ventanas. Se activa o desactiva en **Más ajustes → Iniciar con Windows**; el desinstalador borra la tarea.

## Qué modifica
- El plan Economizador. En Equilibrado solo cambia los límites del SSD.
- **NVMe sin límites** viene activado: quita en ambos planes el ahorro de PCIe y los estados lentos del NVMe, también con batería. Gasta algo más en reposo.
- Los valores originales se guardan en `%APPDATA%\EcoPanel\config.json` antes del primer cambio.
- **Restaurar** los repone; el desinstalador también, y quita el botón y el inicio con Windows.
- El brillo y los 60 Hz se aplican al entrar en Economizador y se reponen al salir.

## Medidor de batería
El porcentaje de Windows depende de la capacidad que declara la batería, que en algunos portátiles salta al enchufar o desenchufar. EcoPanel cuenta los vatios que entran y salen, y aprende cuánta energía contiene cada punto del porcentaje de Windows. Así su porcentaje baja de forma continua.
- El tiempo y el gasto de la sesión cuentan desde que se abre el programa, sin la suspensión.
- El promedio del historial pondera cada sesión por su duración.
- Se guarda en `%APPDATA%\EcoPanel\bateria.json`. El desinstalador pregunta si borrarlo.

## Autor
Diseñado y desarrollado por Omar Ernesto Rivera Hernández. © 2026.

## Requisitos
**Para usarlo:** Windows 11 de 64 bits. El instalador lo incluye todo.

**Para compilarlo:**

| Herramienta | Para qué |
|---|---|
| [Rust](https://rustup.rs) estable, `x86_64-pc-windows-msvc` | Compilar el programa (probado con 1.101) |
| [Visual Studio Build Tools](https://visualstudio.microsoft.com/es/downloads/) con «Desarrollo para el escritorio con C++» | Enlazador y SDK de Windows 11 |
| [Inno Setup 7](https://jrsoftware.org/isinfo.php) | Crear el instalador |

### Dependencias de Rust
Cargo las descarga solo al compilar.

| Crate | Versión | Para qué |
|---|---|---|
| [`slint`](https://crates.io/crates/slint) | 1.19 | Interfaz |
| [`windows`](https://crates.io/crates/windows) | 0.101 | Funciones de Windows: energía, bandeja, pantalla y registro |
| [`serde`](https://crates.io/crates/serde) y [`serde_json`](https://crates.io/crates/serde_json) | 1.0 | Guardar los ajustes y el historial |
| [`slint-build`](https://crates.io/crates/slint-build) | 1.19 | Compilar la interfaz (solo al compilar) |
| [`winresource`](https://crates.io/crates/winresource) | 0.1 | Icono y datos del ejecutable (solo al compilar) |

## Compilar
```powershell
git clone https://github.com/oerh-dev/EcoPanel.git
cd EcoPanel
cargo test --release
powershell -ExecutionPolicy Bypass -File .\compilar.ps1
```

El instalador queda en `dist\EcoPanel-Instalador.exe`. `assets\crear-logos.ps1` regenera los logos.

La interfaz usa [Slint](https://slint.dev) bajo su licencia gratuita, que pide atribución si distribuyes la app.
