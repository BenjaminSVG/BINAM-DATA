# Casos medidos que Binam Data todavia no iguala

`15_fuzzy_extra.txt`: 2 casos de Table.FuzzyJoin (autojoins de ~30 filas, T=0.6) cuyas FILAS coinciden con el motor pero cuyo ORDEN no: con
puntuaciones iguales (misma similitud mostrada y mismo valor matematico) el motor las ordena de una forma que depende del ruido de coma flotante
de su aritmetica (spec notes/10-fuzzy-spec.md, seccion 10.8); pq_m ordena por la puntuacion f64 y deja las empatadas en orden de entrada.
Estan FUERA de `oracle/m/` a proposito: `m_cases.py` carga `oracle/m/*.txt` y anadirlos subiria el ratchet de m_cases.
Cuando se iguale el orden, moverlos a `oracle/m/18_fuzzy_extra.txt`.

Ya movidos a `oracle/m/`: `17_fuzzy.txt` (118 casos) y `18_fuzzy_extra.txt` (el resto de los casos extra, con resultado medido en los comentarios).
