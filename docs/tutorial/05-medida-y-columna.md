# Crear una medida y una columna

- Una **medida** calcula un resultado al momento (un total, un promedio) según lo que muestre el gráfico.
- Una **columna** calcula un valor en **cada fila** y lo guarda en la tabla.

## Medida «Total ventas»

![Modelado, Nueva medida](img/05-medida-1.png)

1. Abre la pestaña **Modelado**.
2. Pulsa **Nueva medida**.

![Barra de fórmulas](img/05-medida-2.png)

1. A la derecha, elige la tabla **ventas**.
2. Escribe el nombre: `Total ventas`.
3. Escribe la fórmula: `SUM(ventas[Importe])`.
4. Pulsa la marca **✓** (o Ctrl+Intro).

![La medida en el panel Datos](img/05-medida-3.png)

1. La medida aparece dentro de **ventas**.

## Columna «Precio unitario»

Sigue en la pestaña **Modelado** y usa la tabla **ventas**.

![Nueva columna](img/05-columna-1.png)

1. Pulsa **Nueva columna**.

![Fórmula de la columna](img/05-columna-2.png)

1. Nombre: `Precio unitario`.
2. Fórmula: `ventas[Importe] / ventas[Unidades]`.
3. Pulsa **✓**.

![Vista de tabla con la columna nueva](img/05-columna-3.png)

1. Abre la **Vista de tabla**. Si se muestra otra tabla, elige **ventas** en el panel **Datos**.
2. La columna **Precio unitario** tiene un valor en cada fila.

**Ojo:** Ctrl+Z no deshace una medida creada. Si no la quieres, elimínala desde el panel **Datos**.

---

[← Relacionar tablas](04-relacionar.md) · [Índice](README.md) · [Hacer gráficos y filtros →](06-graficos-y-filtros.md)
