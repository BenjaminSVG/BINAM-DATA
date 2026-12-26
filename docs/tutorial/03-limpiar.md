# Limpiar datos en el editor de consultas

Importa antes [`pedidos-sucios.csv`](datos/pedidos-sucios.csv). Tiene espacios de más, mayúsculas desordenadas y una fila repetida. El editor no cambia tu archivo: anota una lista de pasos que se repiten en cada actualización.

![Botón Transformar datos](img/03-limpiar-1.png)

1. En **Inicio**, pulsa **Transformar datos**.

## Quitar espacios sobrantes

![Elegir la consulta y la columna](img/03-limpiar-2.png)

1. Haz clic en la consulta **pedidos-sucios**.
2. Haz clic en el encabezado de la columna **Cliente**.
3. Abre la pestaña **Transformar**.

![Formato, Recortar](img/03-limpiar-3.png)

1. Pulsa **Formato**.
2. Elige **Recortar**.

## Ordenar las mayúsculas

![Columna Ciudad y botón Formato](img/03-limpiar-4.png)

1. Haz clic en el encabezado **Ciudad** (con la pestaña **Transformar** abierta).
2. Pulsa **Formato**.

![Poner en mayúsculas cada palabra](img/03-limpiar-5.png)

1. Elige **Poner En Mayúsculas Cada Palabra**.

## Quitar filas repetidas

Se comparan solo las columnas seleccionadas, así que hay que seleccionarlas todas.

![Seleccionar todas las columnas](img/03-limpiar-6.png)

1. Abre la pestaña **Inicio** del editor.
2. Haz clic en el encabezado **Fecha**.
3. Mantén pulsada la tecla **Mayús** y haz clic en el encabezado **Importe**.

![Quitar duplicados](img/03-limpiar-7.png)

1. Pulsa **Quitar filas**.
2. Elige **Quitar duplicados**.

## Aplicar

![Pasos aplicados y Cerrar y aplicar](img/03-limpiar-8.png)

1. En **Pasos aplicados**, para eliminar un paso pulsa su **×**. Conserva los pasos de este ejercicio para aplicar los cambios.
2. Pulsa **Cerrar y aplicar**.

Queda un importe vacío (`null`): es un dato que falta en el origen y no se inventa. Al sumar no cuenta.

---

[← Importar Excel o CSV](02-importar.md) · [Índice](README.md) · [Relacionar tablas →](04-relacionar.md)
