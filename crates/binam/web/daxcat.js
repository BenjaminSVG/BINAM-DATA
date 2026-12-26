"use strict";
/* Binam Data DAX catalog: signature and help of every engine function (crates/dax_eval/src/info_functions.json) that the main
   table in dax.js does not carry. One per line: NAME|parameters|help. Texts are our own. INFO.* share one signature. */
const DAX_MORE = `ACCRINT|issue, first_interest, settlement, rate, par, frequency, [basis], [calc_method]|Interés acumulado de un valor con pagos periódicos.
ACCRINTM|issue, maturity, rate, par, [basis]|Interés acumulado de un valor que paga al vencimiento.
ACOS|number|Arcocoseno, en radianes.
ACOSH|number|Coseno hiperbólico inverso.
ACOT|number|Arcocotangente, en radianes.
ACOTH|number|Cotangente hiperbólica inversa.
ADDMISSINGITEMS|[showAll_column], …, table, groupBy_column, …, [filterTable], …|Añade las combinaciones sin datos que SUMMARIZECOLUMNS omite.
ALLCROSSFILTERED|table|Quita todos los filtros aplicados a una tabla, incluidos los cruzados.
ALLNOBLANKROW|tableOrColumn, [column2], …|Como ALL, sin la fila en blanco de las relaciones no válidas.
AMORDEGRC|cost, date_purchased, first_period, salvage, period, rate, [basis]|Amortización por periodo con coeficiente (sistema francés).
AMORLINC|cost, date_purchased, first_period, salvage, period, rate, [basis]|Amortización lineal por periodo (sistema francés).
APPROXIMATEDISTINCTCOUNT|column|Número aproximado de valores distintos.
ASIN|number|Arcoseno, en radianes.
ASINH|number|Seno hiperbólico inverso.
ATAN|number|Arcotangente, en radianes.
ATANH|number|Tangente hiperbólica inversa.
AVERAGEA|column|Media de una columna contando también textos y lógicos.
BETA.DIST|x, alpha, beta, cumulative, [A], [B]|Distribución beta.
BETA.INV|probability, alpha, beta, [A], [B]|Inversa de la distribución beta acumulada.
BITAND|number1, number2|Y bit a bit.
BITLSHIFT|number, shift_amount|Desplaza los bits a la izquierda.
BITOR|number1, number2|O bit a bit.
BITRSHIFT|number, shift_amount|Desplaza los bits a la derecha.
BITXOR|number1, number2|O exclusivo bit a bit.
CHISQ.DIST|x, deg_freedom, cumulative|Distribución chi cuadrado.
CHISQ.DIST.RT|x, deg_freedom|Cola derecha de la distribución chi cuadrado.
CHISQ.INV|probability, deg_freedom|Inversa de la cola izquierda de chi cuadrado.
CHISQ.INV.RT|probability, deg_freedom|Inversa de la cola derecha de chi cuadrado.
CLOSINGBALANCEMONTH|expression, dates, [filter]|Evalúa la expresión en la última fecha del mes.
CLOSINGBALANCEQUARTER|expression, dates, [filter]|Evalúa la expresión en la última fecha del trimestre.
CLOSINGBALANCEWEEK|expression, calendar, [filter]|Evalúa la expresión en la última fecha de la semana.
CLOSINGBALANCEYEAR|expression, dates, [filter], [year_end_date]|Evalúa la expresión en la última fecha del año.
COLLAPSE|expression, axis, [column], …|Evalúa en un nivel superior del eje (cálculo visual).
COLLAPSEALL|expression, axis|Evalúa en el nivel más alto del eje (cálculo visual).
COLUMNSTATISTICS||Tabla con estadísticas de todas las columnas del modelo.
COMBIN|number, number_chosen|Combinaciones sin repetición.
COMBINA|number, number_chosen|Combinaciones con repetición.
COMBINEVALUES|delimiter, expression, expression, …|Une varios valores en un texto con separador.
CONFIDENCE.NORM|alpha, standard_dev, size|Intervalo de confianza con distribución normal.
CONFIDENCE.T|alpha, standard_dev, size|Intervalo de confianza con distribución t.
CONTAINS|table, column, value, …|TRUE si alguna fila tiene esos valores.
CONTAINSROW|table, value, …|TRUE si la tabla contiene la fila; equivale a IN.
CONTAINSSTRINGEXACT|within_text, find_text|TRUE si el texto contiene la cadena, distinguiendo mayúsculas.
CONVERT|expression, datatype|Convierte una expresión al tipo indicado.
COS|number|Coseno.
COSH|number|Coseno hiperbólico.
COT|number|Cotangente.
COTH|number|Cotangente hiperbólica.
COUNTAX|table, expression|Cuenta los resultados no vacíos de una expresión por fila.
COUPDAYBS|settlement, maturity, frequency, [basis]|Días desde el inicio del cupón hasta la liquidación.
COUPDAYS|settlement, maturity, frequency, [basis]|Días del periodo de cupón de la liquidación.
COUPDAYSNC|settlement, maturity, frequency, [basis]|Días desde la liquidación hasta el siguiente cupón.
COUPNCD|settlement, maturity, frequency, [basis]|Fecha del siguiente cupón tras la liquidación.
COUPNUM|settlement, maturity, frequency, [basis]|Número de cupones entre liquidación y vencimiento.
COUPPCD|settlement, maturity, frequency, [basis]|Fecha del cupón anterior a la liquidación.
CUMIPMT|rate, nper, pv, start_period, end_period, type|Intereses acumulados de un préstamo entre dos periodos.
CUMPRINC|rate, nper, pv, start_period, end_period, type|Capital acumulado de un préstamo entre dos periodos.
CURRENCY|value|Convierte a número decimal fijo.
CURRENTGROUP||Filas del grupo actual, dentro de GROUPBY.
CUSTOMDATA||Contenido de CustomData en la cadena de conexión.
DATESQTD|dates|Fechas del trimestre hasta hoy.
DATESWTD|calendar|Fechas de la semana hasta hoy.
DATEVALUE|date_text|Convierte un texto en fecha.
DB|cost, salvage, life, period, [month]|Amortización por saldo fijo decreciente.
DDB|cost, salvage, life, period, [factor]|Amortización por doble saldo decreciente.
DEGREES|angle|Convierte radianes en grados.
DETAILROWS|measure|Tabla de la expresión de filas de detalle de una medida.
DISC|settlement, maturity, pr, redemption, [basis]|Tasa de descuento de un valor.
DISTINCTCOUNTNOBLANK|column|Número de valores distintos sin contar el blanco.
DOLLARDE|fractional_dollar, fraction|Convierte un precio fraccionario en decimal.
DOLLARFR|decimal_dollar, fraction|Convierte un precio decimal en fraccionario.
DURATION|settlement, maturity, coupon, yld, frequency, [basis]|Duración de Macaulay de un valor.
EARLIEST|column|Valor de la columna en el contexto de fila más externo.
EFFECT|nominal_rate, npery|Tasa de interés anual efectiva.
ENDOFMONTH|dates|Última fecha del mes.
ENDOFQUARTER|dates|Última fecha del trimestre.
ENDOFWEEK|calendar|Última fecha de la semana.
ENDOFYEAR|dates, [year_end_date]|Última fecha del año.
ERROR|text|Provoca un error con el mensaje indicado.
EVALUATEANDLOG|value, [label], [max_rows]|Devuelve el valor y lo anota en el registro de diagnóstico.
EVEN|number|Redondea alejándose de cero hasta el entero par.
EXACT|text1, text2|TRUE si dos textos son idénticos, distinguiendo mayúsculas.
EXP|number|Número e elevado a la potencia indicada.
EXPAND|expression, axis, [column], …|Evalúa en un nivel inferior del eje (cálculo visual).
EXPANDALL|expression, axis|Evalúa en el nivel más bajo del eje (cálculo visual).
EXPON.DIST|x, lambda, cumulative|Distribución exponencial.
EXTERNALMEASURE|name, datatype, source|Medida de un modelo externo.
FACT|number|Factorial.
FALSE||Valor lógico FALSO.
FILTERS|column|Valores que filtran directamente la columna.
FIRST|column, [axis], [orderBy], [blanks], [reset]|Valor de la primera fila del eje (cálculo visual).
FIRSTDATE|dates|Primera fecha del contexto actual.
FIRSTNONBLANK|column, expression|Primer valor con expresión no vacía.
FIRSTNONBLANKVALUE|column, expression|Expresión en el primer valor en que no está vacía.
FIXED|number, [decimals], [no_commas]|Redondea y devuelve el número como texto.
FV|rate, nper, pmt, [pv], [type]|Valor futuro de una inversión.
GCD|number1, number2|Máximo común divisor.
GENERATEALL|table1, table2|Como GENERATE, conservando las filas sin resultado.
GEOMEAN|column|Media geométrica de una columna.
GEOMEANX|table, expression|Media geométrica de una expresión por fila.
HASONEFILTER|column|TRUE si la columna tiene un único valor filtrado directamente.
HOUR|datetime|Hora, de 0 a 23.
IF.EAGER|logical_test, value_if_true, [value_if_false]|Como IF, evaluando siempre las dos ramas.
IGNORE|measure_expression|SUMMARIZECOLUMNS no usa esta expresión para descartar filas vacías.
INTRATE|settlement, maturity, investment, redemption, [basis]|Tasa de interés de un valor totalmente invertido.
IPMT|rate, per, nper, pv, [fv], [type]|Parte de interés de un pago.
ISAFTER|scalar1, scalar2, [order], …|TRUE si la fila va después de los valores indicados.
ISATLEVEL|column|TRUE si la columna está en el nivel actual (cálculo visual).
ISBOOLEAN|value|TRUE si el valor es lógico.
ISCROSSFILTERED|tableOrColumn|TRUE si la columna o su tabla está filtrada de forma cruzada.
ISCURRENCY|value|TRUE si el valor es decimal fijo.
ISDATETIME|value|TRUE si el valor es fecha y hora.
ISDECIMAL|value|TRUE si el valor es decimal fijo.
ISDOUBLE|value|TRUE si el valor es decimal.
ISEMPTY|table|TRUE si la tabla no tiene filas.
ISERROR|value|TRUE si el valor es un error.
ISEVEN|number|TRUE si el número es par.
ISINT64|value|TRUE si el valor es entero.
ISINTEGER|value|TRUE si el valor es entero.
ISLOGICAL|value|TRUE si el valor es lógico.
ISNONTEXT|value|TRUE si el valor no es texto.
ISNUMBER|value|TRUE si el valor es numérico.
ISNUMERIC|value|TRUE si el valor es numérico.
ISO.CEILING|number, [significance]|Redondea hacia arriba al múltiplo indicado.
ISODD|number|TRUE si el número es impar.
ISONORAFTER|scalar1, scalar2, [order], …|TRUE si la fila coincide con los valores o va después.
ISPMT|rate, per, nper, pv|Interés de un periodo con capital constante.
ISSELECTEDMEASURE|measure1, [measure2], …|TRUE si la medida del contexto es una de las indicadas.
ISSTRING|value|TRUE si el valor es texto.
ISSUBTOTAL|column|TRUE si la fila es un subtotal de la columna.
ISTEXT|value|TRUE si el valor es texto.
LAST|column, [axis], [orderBy], [blanks], [reset]|Valor de la última fila del eje (cálculo visual).
LASTDATE|dates|Última fecha del contexto actual.
LASTNONBLANK|column, expression|Último valor con expresión no vacía.
LASTNONBLANKVALUE|column, expression|Expresión en el último valor en que no está vacía.
LCM|number1, number2|Mínimo común múltiplo.
LINEST|columnY, columnX, …, [const]|Recta de mínimos cuadrados a partir de columnas.
LINESTX|table, expressionY, expressionX, …, [const]|Recta de mínimos cuadrados a partir de expresiones por fila.
LN|number|Logaritmo natural.
LOG|number, [base]|Logaritmo en la base indicada (10 por defecto).
LOG10|number|Logaritmo en base 10.
LOOKUP|expression, column, value, …|Evalúa la expresión en la celda indicada del visual.
LOOKUPWITHTOTALS|expression, column, value, …|Como LOOKUP; las columnas omitidas se toman en su total.
MATCHBY|column, …|Columnas que identifican la fila actual en funciones de ventana.
MAXA|column|Máximo de una columna contando textos y lógicos.
MDURATION|settlement, maturity, coupon, yld, frequency, [basis]|Duración modificada de un valor.
MEDIAN|column|Mediana de una columna.
MEDIANX|table, expression|Mediana de una expresión por fila.
MINA|column|Mínimo de una columna contando textos y lógicos.
MINUTE|datetime|Minuto, de 0 a 59.
MROUND|number, multiple|Redondea al múltiplo más próximo.
NAMEOF|column_or_measure|Nombre completo de una columna o medida, como texto.
NATURALJOINUSAGE|table|Activa una combinación natural como filtro.
NATURALLEFTOUTERJOIN|left, right|Combinación externa izquierda natural.
NETWORKDAYS|start_date, end_date, [weekend], [holidays]|Días laborables entre dos fechas.
NEXT|column, [steps], [axis], [orderBy], [blanks], [reset]|Valor de una fila posterior del eje (cálculo visual).
NEXTDAY|dates|Día siguiente.
NEXTMONTH|dates|Fechas del mes siguiente.
NEXTQUARTER|dates|Fechas del trimestre siguiente.
NEXTWEEK|calendar|Fechas de la semana siguiente.
NEXTYEAR|dates, [year_end_date]|Fechas del año siguiente.
NOMINAL|effect_rate, npery|Tasa de interés anual nominal.
NONVISUAL|expression|Marca un filtro como no visual en SUMMARIZECOLUMNS.
NORM.DIST|x, mean, standard_dev, cumulative|Distribución normal.
NORM.INV|probability, mean, standard_dev|Inversa de la distribución normal acumulada.
NORM.S.DIST|z, cumulative|Distribución normal estándar.
NORM.S.INV|probability|Inversa de la normal estándar acumulada.
NPER|rate, pmt, pv, [fv], [type]|Número de periodos de una inversión.
ODD|number|Redondea alejándose de cero hasta el entero impar.
ODDFPRICE|settlement, maturity, issue, first_coupon, rate, yld, redemption, frequency, [basis]|Precio de un valor con primer periodo irregular.
ODDFYIELD|settlement, maturity, issue, first_coupon, rate, pr, redemption, frequency, [basis]|Rendimiento de un valor con primer periodo irregular.
ODDLPRICE|settlement, maturity, last_interest, rate, yld, redemption, frequency, [basis]|Precio de un valor con último periodo irregular.
ODDLYIELD|settlement, maturity, last_interest, rate, pr, redemption, frequency, [basis]|Rendimiento de un valor con último periodo irregular.
OPENINGBALANCEMONTH|expression, dates, [filter]|Evalúa la expresión al cierre del mes anterior.
OPENINGBALANCEQUARTER|expression, dates, [filter]|Evalúa la expresión al cierre del trimestre anterior.
OPENINGBALANCEWEEK|expression, calendar, [filter]|Evalúa la expresión al cierre de la semana anterior.
OPENINGBALANCEYEAR|expression, dates, [filter], [year_end_date]|Evalúa la expresión al cierre del año anterior.
PATH|id_column, parent_column|Ruta de identificadores desde la raíz hasta la fila.
PATHCONTAINS|path, item|TRUE si el elemento está en la ruta.
PATHITEM|path, position, [type]|Elemento de la ruta contando desde la izquierda.
PATHITEMREVERSE|path, position, [type]|Elemento de la ruta contando desde la derecha.
PATHLENGTH|path|Número de elementos de la ruta.
PDURATION|rate, pv, fv|Periodos necesarios para alcanzar un valor.
PERCENTILE.EXC|column, k|Percentil k, extremos excluidos.
PERCENTILE.INC|column, k|Percentil k, extremos incluidos.
PERCENTILEX.EXC|table, expression, k|Percentil k de una expresión por fila, extremos excluidos.
PERCENTILEX.INC|table, expression, k|Percentil k de una expresión por fila, extremos incluidos.
PERMUT|number, number_chosen|Número de permutaciones.
PI||Número pi.
PMT|rate, nper, pv, [fv], [type]|Pago periódico de un préstamo.
POISSON.DIST|x, mean, cumulative|Distribución de Poisson.
PPMT|rate, per, nper, pv, [fv], [type]|Parte de capital de un pago.
PREVIOUS|column, [steps], [axis], [orderBy], [blanks], [reset]|Valor de una fila anterior del eje (cálculo visual).
PREVIOUSDAY|dates|Día anterior.
PREVIOUSMONTH|dates|Fechas del mes anterior.
PREVIOUSQUARTER|dates|Fechas del trimestre anterior.
PREVIOUSWEEK|calendar|Fechas de la semana anterior.
PREVIOUSYEAR|dates, [year_end_date]|Fechas del año anterior.
PRICE|settlement, maturity, rate, yld, redemption, frequency, [basis]|Precio de un valor con interés periódico.
PRICEDISC|settlement, maturity, discount, redemption, [basis]|Precio de un valor con descuento.
PRICEMAT|settlement, maturity, issue, rate, yld, [basis]|Precio de un valor que paga interés al vencimiento.
PRODUCT|column|Producto de los números de una columna.
PRODUCTX|table, expression|Producto de una expresión por fila.
PV|rate, nper, pmt, [fv], [type]|Valor actual de una inversión.
QUARTER|date|Trimestre, de 1 a 4.
QUOTIENT|numerator, denominator|Parte entera de una división.
RADIANS|angle|Convierte grados en radianes.
RAND||Número aleatorio entre 0 y 1.
RANDBETWEEN|bottom, top|Entero aleatorio entre dos valores.
RANGE|step, [includeCurrent], [axis], [orderBy], [blanks], [reset]|Intervalo de filas del eje (cálculo visual).
RANK|[ties], [relation], [orderBy], [blanks], [partitionBy], [matchBy], [reset]|Posición de la fila actual en su partición.
RANK.EQ|value, column, [order]|Posición de un número en una columna.
RATE|nper, pmt, pv, [fv], [type], [guess]|Tasa de interés por periodo.
RECEIVED|settlement, maturity, investment, discount, [basis]|Importe recibido al vencimiento.
REPLACE|old_text, start_num, num_chars, new_text|Sustituye parte de un texto por su posición.
REPT|text, num_times|Repite un texto.
ROLLUP|groupBy_column, …|Añade subtotales a SUMMARIZE.
ROLLUPADDISSUBTOTAL|[grandtotalFilter], groupBy_column, isSubtotal_name, [groupLevelFilter], …|Añade subtotales y su columna indicadora a SUMMARIZECOLUMNS.
ROLLUPGROUP|groupBy_column, …|Trata varias columnas como un solo nivel de subtotal.
ROLLUPISSUBTOTAL|[grandtotalFilter], groupBy_column, isSubtotal_column, [groupLevelFilter], …|Empareja grupos y columnas de subtotal en ADDMISSINGITEMS.
ROWNUMBER|[relation], [orderBy], [blanks], [partitionBy], [matchBy], [reset]|Número único de la fila en su partición.
RRI|nper, pv, fv|Tasa equivalente al crecimiento de una inversión.
SAMPLE|n_value, table, orderBy_expression, [order], …|Muestra de N filas de una tabla.
SAMPLEAXISWITHLOCALMINMAX|count, table, axis, measure, minResolution, [seriesColumn], …|Muestra puntos conservando mínimos y máximos locales.
SAMPLECARTESIANPOINTSBYCOVER|count, table, x_axis, y_axis, [radius], …|Muestra puntos cubriendo el plano de un gráfico de dispersión.
SECOND|datetime|Segundo, de 0 a 59.
SELECTEDMEASURE||Medida a la que se aplica el elemento de cálculo.
SELECTEDMEASUREFORMATSTRING||Cadena de formato de la medida del contexto.
SELECTEDMEASURENAME||Nombre de la medida del contexto.
SIGN|number|Signo del número: 1, 0 o -1.
SIN|number|Seno.
SINH|number|Seno hiperbólico.
SLN|cost, salvage, life|Amortización lineal de un periodo.
SQRTPI|number|Raíz cuadrada del número multiplicado por pi.
STARTOFMONTH|dates|Primera fecha del mes.
STARTOFQUARTER|dates|Primera fecha del trimestre.
STARTOFWEEK|calendar|Primera fecha de la semana.
STARTOFYEAR|dates, [year_end_date]|Primera fecha del año.
STDEV.P|column|Desviación estándar de la población.
STDEV.S|column|Desviación estándar de una muestra.
STDEVX.P|table, expression|Desviación estándar de la población por fila.
STDEVX.S|table, expression|Desviación estándar de una muestra por fila.
SUBSTITUTEWITHINDEX|table, name, indexTable, orderBy_expression, [order], …|Reemplaza columnas comunes por su índice en otra tabla.
SYD|cost, salvage, life, per|Amortización por suma de dígitos de los años.
T.DIST|x, deg_freedom, cumulative|Distribución t de Student.
T.DIST.2T|x, deg_freedom|Distribución t de dos colas.
T.DIST.RT|x, deg_freedom|Cola derecha de la distribución t.
T.INV|probability, deg_freedom|Inversa de la cola izquierda de la distribución t.
T.INV.2T|probability, deg_freedom|Inversa de dos colas de la distribución t.
TABLEOF|column_or_measure|Tabla a la que pertenece una columna o medida.
TAN|number|Tangente.
TANH|number|Tangente hiperbólica.
TBILLEQ|settlement, maturity, discount|Rendimiento equivalente a bono de una letra del Tesoro.
TBILLPRICE|settlement, maturity, discount|Precio de una letra del Tesoro.
TBILLYIELD|settlement, maturity, pr|Rendimiento de una letra del Tesoro.
TEXTCONTAINS|within_text, find_text|TRUE si el texto contiene la cadena.
TEXTSIMILARITY|text1, text2|Parecido entre dos textos.
TIME|hour, minute, second|Hora a partir de horas, minutos y segundos.
TIMEVALUE|time_text|Convierte un texto en hora.
TOCSV|table, [max_rows], [delimiter], [include_headers]|Convierte una tabla en texto CSV.
TOJSON|table, [max_rows]|Convierte una tabla en texto JSON.
TOPNSKIP|n, skip, table, orderBy_expression, [order], …|Salta filas y devuelve las N siguientes.
TOTALQTD|expression, dates, [filter]|Acumulado del trimestre hasta la fecha.
TOTALWTD|expression, calendar, [filter]|Acumulado de la semana hasta la fecha.
TRUE||Valor lógico VERDADERO.
TRUNC|number, [num_digits]|Quita los decimales sin redondear.
UNICHAR|number|Carácter Unicode de un código.
UNICODE|text|Código Unicode del primer carácter.
USERCULTURE||Configuración regional del usuario.
USERNAME||Dominio y nombre del usuario conectado.
USEROBJECTID||Identificador de objeto del usuario.
USERPRINCIPALNAME||Nombre principal (correo) del usuario conectado.
UTCNOW||Fecha y hora actuales en UTC.
UTCTODAY||Fecha actual en UTC.
VALUE|text|Convierte un texto en número.
VAR.P|column|Varianza de la población.
VAR.S|column|Varianza de una muestra.
VARX.P|table, expression|Varianza de la población por fila.
VARX.S|table, expression|Varianza de una muestra por fila.
VDB|cost, salvage, life, start_period, end_period, [factor], [no_switch]|Amortización por saldo decreciente entre dos periodos.
WEEKDAY|date, [return_type]|Día de la semana como número.
WEEKNUM|date, [return_type]|Número de semana del año.
XIRR|table, values, dates, [guess], [alternateResult]|Tasa interna de retorno con fechas irregulares.
XNPV|table, values, dates, rate|Valor actual neto con fechas irregulares.
YEARFRAC|start_date, end_date, [basis]|Fracción de año entre dos fechas.
YIELD|settlement, maturity, rate, pr, redemption, frequency, [basis]|Rendimiento de un valor con interés periódico.
YIELDDISC|settlement, maturity, pr, redemption, [basis]|Rendimiento anual de un valor con descuento.
YIELDMAT|settlement, maturity, issue, rate, pr, [basis]|Rendimiento anual de un valor que paga al vencimiento.`;
const DAX_INFO = "ALTERNATEOFDEFINITIONS ANNOTATIONS ATTRIBUTEHIERARCHIES ATTRIBUTEHIERARCHYSTORAGES CALCDEPENDENCY CALCULATIONGROUPS CALCULATIONITEMS CALENDARCOLUMNGROUPS CALENDARCOLUMNREFERENCES CALENDARS CATALOGS CHANGEDPROPERTIES COLUMNPARTITIONSTORAGES COLUMNPERMISSIONS COLUMNS COLUMNSTORAGES CSDLMETADATA CULTURES DATACOVERAGEDEFINITIONS DATASOURCES DELTATABLEMETADATASTORAGES DEPENDENCIES DETAILROWSDEFINITIONS DICTIONARYSTORAGES EXCLUDEDARTIFACTS EXPRESSIONS EXTENDEDPROPERTIES FORMATSTRINGDEFINITIONS FUNCTIONS GENERALSEGMENTMAPSEGMENTMETADATASTORAGES GROUPBYCOLUMNS HIERARCHIES HIERARCHYSTORAGES KPIS LEVELS LINGUISTICMETADATA MEASURES MODEL OBJECTTRANSLATIONS PARQUETFILESTORAGES PARTITIONS PARTITIONSTORAGES PERSPECTIVECOLUMNS PERSPECTIVEHIERARCHIES PERSPECTIVEMEASURES PERSPECTIVES PERSPECTIVETABLES PROPERTIES QUERYGROUPS REFRESHPOLICIES RELATEDCOLUMNDETAILS RELATIONSHIPINDEXSTORAGES RELATIONSHIPS RELATIONSHIPSTORAGES ROLEMEMBERSHIPS ROLES SEGMENTMAPSTORAGES SEGMENTSTORAGES STORAGEFILES STORAGEFOLDERS STORAGETABLECOLUMNS STORAGETABLECOLUMNSEGMENTS STORAGETABLES TABLEPERMISSIONS TABLES TABLESTORAGES USERDEFINEDFUNCTIONS VARIATIONS VIEW.COLUMNS VIEW.MEASURES VIEW.RELATIONSHIPS VIEW.TABLES".split(" ");
