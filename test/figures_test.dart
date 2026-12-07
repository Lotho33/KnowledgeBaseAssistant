import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/ui/citations.dart';
import 'package:knowledge_base_assistant/ui/cited_figures.dart';
import 'package:knowledge_base_assistant/ui/home.dart';
import 'package:knowledge_base_assistant/ui/widgets.dart';
import 'package:material_ui/material_ui.dart';

// PNG 1×1 valido.
final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==',
);

void main() {
  test('fonti citate: pagine e paragrafi, senza ripetizioni', () {
    final s = citedSources(
      'Apri la giacenza [D10 p.23]. Vedi anche [D10 p.23; D5 §4.2] '
      'e [D8 p.1 riga 12]. Senza pagina: [D3].',
    );
    expect(s.map((c) => '${c.documentId}:${c.page}:${c.section}').toList(), [
      '10:23:null',
      '5:null:4.2',
      '8:1:null',
    ]);
    expect(citedSources('[D1 p.1] [D1 p.2] [D1 p.3]', max: 2).length, 2);
  });

  test('indicatore del contesto senza «X / Y»', () {
    final t = contextPillText(fullContext: false, kbTokens: 132000);
    expect(t, contains('Ricerca mirata'));
    expect(t, isNot(contains('/')));
    expect(
      contextPillTooltip(
        fullContext: false,
        openRouter: true,
        kbTokens: 132000,
        budget: 35000,
      ),
      contains('funzionamento normale'),
    );
  });

  test('date leggibili', () {
    expect(formatDateTime('2026-12-04 09:05:00'), '4/12/2026 alle 09:05');
    expect(formatDateTime('mai'), 'mai');
  });

  test('intervalli di pagine: una fonte per pagina', () {
    final s = citedSources(
      'Filmatura [D2 p.6‑8]; vedi anche [D2 pp. 7-9] e [D5 p.40–200]',
    );
    expect(s.map((c) => '${c.documentId}:${c.page}').toList(), [
      '2:6', '2:7', '2:8', '2:9',
      // Intervalli lunghi: solo le prime pagine.
      for (var p = 40; p < 48; p++) '5:$p',
    ]);
  });

  for (final width in [320.0, 1000.0]) {
    testWidgets('miniature senza overflow a $width px e ingrandimento', (
      t,
    ) async {
      t.view.physicalSize = Size(width, 900);
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.reset);
      CitedFigure? opened;
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SingleChildScrollView(
              child: FigureStrip(
                figures: [
                  for (var p = 20; p < 24; p++) CitedFigure(10, p, _png),
                ],
                onOpenPage: (f) => opened = f,
              ),
            ),
          ),
        ),
      );
      expect(t.takeException(), isNull);
      expect(find.text('Immagini dalle pagine citate'), findsOneWidget);
      expect(find.text('D10 p.21'), findsOneWidget);
      await t.tap(find.text('D10 p.21'));
      await t.pumpAndSettle();
      expect(t.takeException(), isNull);
      await t.tap(find.text('Apri D10 a pagina 21'));
      await t.pumpAndSettle();
      expect(opened?.page, 21);
    });
  }
}
