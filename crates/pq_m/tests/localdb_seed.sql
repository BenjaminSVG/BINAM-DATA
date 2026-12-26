-- Base de prueba de Binam Data en LocalDB (datos inventados). Solo crea/rellena binam_prueba.
-- sqlcmd -S "(localdb)\MSSQLLocalDB" -E -b -f 65001 -i crates/pq_m/tests/localdb_seed.sql
SET NOCOUNT ON;
IF DB_ID('binam_prueba') IS NULL CREATE DATABASE binam_prueba;
GO
USE binam_prueba;
GO
DROP VIEW IF EXISTS dbo.VentasPorRegion;
DROP TABLE IF EXISTS dbo.Ventas, dbo.Cliente, dbo.Producto, dbo.Fecha;
GO
CREATE TABLE dbo.Cliente (IdCliente int PRIMARY KEY, Nombre varchar(60) NOT NULL, Ciudad nvarchar(40) NULL, [Región] varchar(20) NOT NULL);
CREATE TABLE dbo.Producto (IdProducto int PRIMARY KEY, Producto nvarchar(60) NOT NULL, [Categoría] varchar(30) NULL, Precio money NOT NULL);
CREATE TABLE dbo.Fecha (Fecha date PRIMARY KEY, [Año] int NOT NULL, Mes tinyint NOT NULL, Alta datetime2(3) NOT NULL);
CREATE TABLE dbo.Ventas (IdVenta int PRIMARY KEY, Fecha date NOT NULL, IdCliente int NOT NULL, IdProducto int NOT NULL,
  Unidades int NULL, Importe decimal(12,2) NULL, Devuelta bit NOT NULL, Nota varchar(50) NULL, Registrado datetime NOT NULL);
GO
WITH n AS (SELECT TOP (500) ROW_NUMBER() OVER (ORDER BY (SELECT 1)) AS i FROM sys.all_objects a CROSS JOIN sys.all_objects b)
INSERT dbo.Cliente SELECT i, CONCAT(CHOOSE(i % 5 + 1, 'José', 'María', 'Íñigo', 'Zoë', 'Begoña'), ' Núñez ', i),
  CASE WHEN i % 11 = 0 THEN NULL ELSE CHOOSE(i % 4 + 1, N'Córdoba', N'Logroño', N'Ávila', N'Łódź') END,
  CHOOSE(i % 4 + 1, 'Norte', 'Sur', 'Este', 'Oeste') FROM n;
WITH n AS (SELECT TOP (60) ROW_NUMBER() OVER (ORDER BY (SELECT 1)) AS i FROM sys.all_objects)
INSERT dbo.Producto SELECT i, CONCAT(N'Artículo ñ-', i), CASE WHEN i % 13 = 0 THEN NULL ELSE CHOOSE(i % 3 + 1, 'Papelería', 'Electrónica', 'Jardín') END,
  CAST(1.25 * i AS money) FROM n;
WITH n AS (SELECT TOP (730) ROW_NUMBER() OVER (ORDER BY (SELECT 1)) - 1 AS i FROM sys.all_objects)
INSERT dbo.Fecha SELECT d, YEAR(d), MONTH(d), DATEADD(millisecond, i, CAST(d AS datetime2(3))) FROM n CROSS APPLY (SELECT DATEADD(day, i, CAST('2025-01-01' AS date)) AS d) x;
WITH n AS (SELECT TOP (25000) ROW_NUMBER() OVER (ORDER BY (SELECT 1)) AS i FROM sys.all_objects a CROSS JOIN sys.all_objects b)
INSERT dbo.Ventas SELECT i, DATEADD(day, i % 730, '2025-01-01'), i % 500 + 1, i % 60 + 1,
  CASE WHEN i % 17 = 0 THEN NULL ELSE i % 9 + 1 END, CASE WHEN i % 23 = 0 THEN NULL ELSE CAST((i % 997) * 1.37 AS decimal(12,2)) END,
  CASE WHEN i % 31 = 0 THEN 1 ELSE 0 END, CASE WHEN i % 7 = 0 THEN 'Envío urgente' WHEN i % 5 = 0 THEN '' END,
  DATEADD(second, i, CAST('2025-01-01' AS datetime)) FROM n;
GO
CREATE VIEW dbo.VentasPorRegion AS SELECT c.[Región], COUNT_BIG(*) AS Ventas, SUM(v.Importe) AS Importe FROM dbo.Ventas v JOIN dbo.Cliente c ON c.IdCliente = v.IdCliente GROUP BY c.[Región];
GO
