# exec'd by format_cases.py: appends locale sweeps and quirk probes to `cases` (uses q and cases from the caller)
L10 = ["en-US", "en-GB", "es-ES", "es-MX", "de-DE", "fr-FR", "pt-BR", "it-IT", "ja-JP", "nl-NL"]
for l in L10:
    for m in range(1, 13):
        for f in ["mmmm", "mmm"]: cases.append(f"FORMAT(DATE(2024,{m},1), {q(f)}, {q(l)})")
    for d in range(3, 10):
        for f in ["dddd", "ddd", "w", "ww"]: cases.append(f"FORMAT(DATE(2024,3,{d}), {q(f)}, {q(l)})")
    for f in ["General Date", "Long Date", "Medium Date", "Short Date", "Long Time", "Medium Time", "Short Time", "ddddd", "dddddd", "ttttt", "c", "h:mm AM/PM", "AM/PM", "hh:mm:ss"]:
        for v in ["DATE(2024,3,5)+TIME(14,7,9)", "DATE(2024,3,5)+TIME(9,7,9)"]: cases.append(f"FORMAT({v}, {q(f)}, {q(l)})")
    for f in ["Currency", "Standard", "Percent", "Fixed", "General Number", "$#,##0.00", "#,##0.00 €"]:
        for v in ["1234567.891", "-1234567.891", "0.256", "-0.5"]: cases.append(f"FORMAT({v}, {q(f)}, {q(l)})")
D = "DATE(2024,3,5)+TIME(14,7,9)"
extra = [
 ('-0.004', '0;(0);zero'), ('0.004', '0;(0);zero'), ('0', '0;(0);zero'), ('0', '#,##0.00;;"zero"'), ('-1234.5', '#,##0.0;[Red]-#,##0.0'), ('1234.5', '[Red]0'),
 ('5', '*-0'), ('5', '_(0'), ('1E15', 'General Number'), ('1E14', 'General Number'), ('123456789012345', 'General Number'), ('1234567890123456', 'General Number'),
 ('1E-10', 'General Number'), ('1E-15', 'General Number'), ('0.1+0.2', 'General Number'), ('1/3', 'General Number'), ('100000000000000000000', 'General Number'),
 ('1234.5', '0.0%;;'), ('5', '00;;'), ('-5', '00;;'), ('0.5', '0.00;(0.00)'), ('1E15', '#,##0.00'), ('0', '#,##0.00;(#,##0.00);"-"'), ('-0', '0'), ('-0.0001', '0'),
 ('-0.0001', '0.00'), ('-0.0001', 'General Number'), ('0.5', '0.00,'), ('1234567', '0.0,'), ('1234', '0,0'), ('1234', '0,000'), ('123456789', '000-00-0000'),
 ('5551234', '(000) 000-0000'), ('5551234567', '(000) 000-0000'), ('12', '000000'), ('1234.5', '#,##0.00 [$EUR]'), ('1234.5', '€#,##0.00'), ('1234.5', '0 "m""2"'),
 ('-1234.5', '-0.0'), ('1234.5', '+0.0'), ('1234.5', '0.0 %%'), ('0.5', '0%%'), ('1234.5', '#,##0.00;'), ('-1234.5', '#,##0.00;'), ('-1234.5', '#,##0.00;;'),
 ('1234.5', ';0'), ('-1234.5', ';0'), ('1234.5', '##0.0E+0'), ('12345.678', '##0.0E+0'), ('0.00012345', '##0.0E+0'), ('1234.5', '0.00E+000'), ('1234.5', '#.#E+0'),
 ('1234.5', '0.0e+00'), ('1234.5', '0.0E 00'), ('1234.5', '0.0e-00'), ('59', 'dd/mm/yyyy'), ('60', 'dd/mm/yyyy'), ('61', 'dd/mm/yyyy'), ('0', 'dd/mm/yyyy'),
 ('1', 'dd/mm/yyyy'), ('-5', 'dd/mm/yyyy'), ('2958465', 'dd/mm/yyyy'), ('2958466', 'dd/mm/yyyy'), ('0.999999', 'hh:mm:ss'), ('0.9999999', 'hh:mm:ss'),
 (D, 'mm:ss'), (D, 'hh:mm'), (D, 'mm'), (D, 'h m'), (D, 'm s'), (D, 'm:s'), (D, 'mm yyyy hh'), (D, 'hh \\h mm'), (D, 'hh "h" mm "m"'), (D, 'd mmm yy'),
 (D, 'dd-mmm-yyyy hh:mm AM/PM'), (D, '0'), (D, '#,0.00'), (D, '0 "d"'), (D, 'yyyy 0'), (D, 'Percent'), (D, 'Yes/No'), (D, 'Scientific'), (D, '@'),
 ('"abc"', 'dd'), ('"abc"', '@@@'), ('"abc"', '!@'), ('"abc"', '@;x'), ('"abc"', '>@'), ('"Abc"', '<@'), ('"abc"', 'Currency'), ('"abc"', 'Yes/No'),
 ('TRUE()', '#'), ('TRUE()', 'dd/mm/yyyy'), ('TRUE()', 'Currency'), ('TRUE()', '@'), ('TRUE()', 'Long Date'),
 ('1234.5', 'general number'), ('1234.5', 'CURRENCY'), ('1234.5', 'Euro'), ('0.5', 'Percent;x'), ('1234.5', '0.0;0.00'), ('1234.5', 'Fixed;x'),
]
for v, f in extra: cases.append(f"FORMAT({v}, {q(f)})")
