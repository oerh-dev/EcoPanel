# EcoPanel

Panel para Windows 11 que alterna los planes **Economizador** y **Equilibrado**, y ajusta cuánto ahorra Economizador.

## Cómo se abre
- Icono de la bandeja, junto al reloj. Con clic derecho, menú rápido.
- `Ctrl + Alt + B`.
- Botón junto a la tuerca de Acciones rápidas (`Win + A`). Usa `QuickSettingsEntrypointConfiguration.json`, un mecanismo de Windows para fabricantes sin documentación pública: una actualización podría quitarlo. Al añadirlo o quitarlo, EcoPanel reinicia solo el proceso de Windows que dibuja ese panel (`ShellHost`), que vuelve a abrirse solo.

El icono junto a la tuerca es verde en Economizador y azul en los demás planes. Windows solo relee la imagen al recargar el panel, así que EcoPanel lo recarga unos segundos después de cambiar de plan y nunca con `Win + A` abierto. Se desactiva en **Más ajustes → Icono según el plan**.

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

## Compilar
`compilar.ps1` genera `dist\EcoPanel-Instalador.exe`. `assets\crear-logos.ps1` regenera los logos.

La interfaz usa [Slint](https://slint.dev) bajo su licencia gratuita, que pide atribución si distribuyes la app.
