# Importar Excel o CSV

Puedes practicar con los archivos inventados de la carpeta [`datos`](datos).

## Un CSV

![Menú Obtener datos](img/02-importar-1.png)

1. En la pestaña **Inicio**, pulsa **Obtener datos**.
2. Elige **Texto o CSV**.

![Ventana para elegir el archivo](img/02-importar-2.png)

1. Pulsa **Examinar…** y elige `ventas.csv`.
2. Pulsa **Siguiente**.

![Vista previa de los datos](img/02-importar-3.png)

1. Mira la vista previa. Si todo sale en una sola columna, cambia el **Delimitador** (coma, punto y coma…).
2. Pulsa **Cargar**.

![La tabla en el panel Datos](img/02-importar-4.png)

1. En el panel **Datos**, haz clic en **ventas** para ver las columnas.
2. El signo **Σ** de **Importe** indica que es una columna numérica que se puede sumar.

## Un Excel

![Menú Obtener datos con Libro de Excel marcado](img/02-excel-menu.png)

1. En **Inicio**, pulsa **Obtener datos**.
2. Elige **Libro de Excel**.

![Selección del archivo de ejemplo de Excel](img/02-excel-archivo.png)

1. Pulsa **Examinar…** y elige `ventas.xlsx`.
2. Pulsa **Siguiente**.

![Elegir las hojas del libro](img/02-importar-excel.png)

1. Marca la hoja o las hojas que quieres (aquí, **Ventas**).
2. Pulsa **Cargar**.

> **Importante, en el navegador:** si eliges el archivo con **Examinar…**, el informe guarda una **copia**. Si luego cambias el archivo, tienes que importarlo de nuevo. Ver [Actualizar datos](09-actualizar.md#actualizar-ahora).

## Tablas sugeridas de Excel

Si una hoja tiene un título o varios bloques separados, **Elegir datos** muestra además la carpeta **Tablas sugeridas**. Prueba con [`bloques.xlsx`](datos/bloques.xlsx).

![Tablas sugeridas de un libro de Excel](img/02-sugeridas.png)

1. Abre la carpeta **Tablas sugeridas**.
2. Marca la tabla que quieras; la vista previa muestra sus columnas sin el título.
3. Pulsa **Cargar**.

## Seleccionar tablas relacionadas

Solo en **SQL Server** y **SQLite**: usa las claves foráneas de la base. Prueba con [`tienda.db`](datos/tienda.db).

![Una tabla marcada y el botón de tablas relacionadas](img/02-relacionadas-1.png)

1. Marca una tabla, por ejemplo **pedidos**.
2. Pulsa **Seleccionar tablas relacionadas**.

![Las tablas relacionadas quedan marcadas](img/02-relacionadas-2.png)

1. Se marca **clientes**, a la que apunta **pedidos**.
2. También **lineas**, que apunta a **pedidos**.
3. Pulsa **Cargar**. Cada pulsación del botón avanza un solo salto.

---

[← Abrir el programa y conocer sus zonas](01-abrir-y-zonas.md) · [Índice](README.md) · [Limpiar datos en el editor de consultas →](03-limpiar.md)
