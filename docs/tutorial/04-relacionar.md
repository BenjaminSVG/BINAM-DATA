# Relacionar tablas

Una relación une dos tablas por una columna común. Importa [`ventas.csv`](datos/ventas.csv) y [`ciudades.csv`](datos/ciudades.csv): ambas tienen **Ciudad**. Con la relación, puedes sumar ventas por departamento.

![Vista de modelo](img/04-relacion-1.png)

1. Abre la **vista de modelo** en la barra izquierda.
2. Pulsa **Administrar relaciones**.

Puede que Binam Data ya haya creado alguna relación solo. Si la que quieres ya está en la lista, no hace falta crearla.

![Ventana Administrar relaciones](img/04-relacion-2.png)

1. Pulsa **Nueva relación…**.

![Crear la relación](img/04-relacion-3.png)

1. En la primera lista elige **ventas**.
2. Haz clic en su encabezado **Ciudad**.
3. En la segunda lista elige **ciudades**.
4. Haz clic en su encabezado **Ciudad**.
5. Comprueba que **Cardinalidad** dice **Varios a uno (\*:1)**.
6. Pulsa **Aceptar**. Al crear la relación, el cuadro se cierra y vuelves a la vista de modelo.

![La relación dibujada](img/04-relacion-4.png)

1. La línea entre las tablas es la relación: muchas ventas (\*) para una ciudad (1).

La tabla del lado «1» no puede tener ciudades repetidas, y los nombres deben escribirse igual en las dos.

---

[← Limpiar datos en el editor de consultas](03-limpiar.md) · [Índice](README.md) · [Crear una medida y una columna →](05-medida-y-columna.md)
