# Primeros pasos con Binam Data

En esta guía vas a importar una tabla de ventas ficticias, comparar los importes por ciudad y guardar el informe para abrirlo más tarde.

## 1. Abre la aplicación

En Windows de 64 bits, abre Binam Data desde el menú Inicio si ya lo instalaste. Si tienes la edición portátil, abre `BinamData-portable.exe`. Si aún necesitas la aplicación, consulta [Instalar en Windows](../README.md#instalar-en-windows).

## 2. Carga las ventas

1. Descarga [ventas.csv](../ejemplos/ventas.csv). Si GitHub muestra la tabla en el navegador, usa **Download raw file** para guardar el archivo.
2. En la pantalla de inicio de Binam Data, elige **Informe en blanco**.
3. Ve a **Inicio → Obtener datos → Texto o CSV**. Pulsa **Examinar…**, selecciona `ventas.csv` y pulsa **Siguiente**.
4. En la vista previa, comprueba que aparecen las columnas **Mes**, **Ciudad**, **Producto**, **Unidades** e **Importe**. Si todo aparece en una sola columna, elige **Coma** en **Delimitador**. Si las tildes aparecen mal, selecciona **Unicode (UTF-8)** en **Origen de archivo**. Pulsa **Cargar**.

## 3. Compara los importes por ciudad

1. En la vista de informe, selecciona **Gráfico de columnas agrupadas** en el panel **Visualizaciones**.
2. En el panel **Datos**, abre la tabla **ventas** y arrastra **Ciudad** a **Eje X** e **Importe** a **Eje Y**.
3. Comprueba que el gráfico suma los importes de cada ciudad. Con el archivo de ejemplo, el total es 160 para Asunción, 125 para Encarnación y 145 para Luque.

## 4. Guarda y vuelve a abrir el informe

Usa **Archivo → Guardar como** y guárdalo como `ventas-por-ciudad.binam`. Para continuar más tarde, elige **Archivo → Abrir** y selecciona ese archivo.

Si prefieres explorar un informe ya armado, elige **Inicio → Obtener datos → Más… → Otro → Datos de ejemplo** y pulsa **Siguiente**. Se carga el proyecto de ventas integrado, con varias tablas y gráficos preparados.

[Preguntas frecuentes](PREGUNTAS-FRECUENTES.md) · [Guía de usuario](GUIA-USUARIO.md)
