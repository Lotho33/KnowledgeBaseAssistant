import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/ui/settings_page.dart';
import 'package:knowledge_base_assistant/ui/widgets.dart';
import 'package:material_ui/material_ui.dart';

Future<void> pumpAt(WidgetTester t, double width, Widget child) async {
  t.view.physicalSize = Size(width, 800);
  t.view.devicePixelRatio = 1;
  addTearDown(t.view.reset);
  await t.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Padding(padding: const EdgeInsets.all(12), child: child),
      ),
    ),
  );
}

void main() {
  const options = [
    ('gemini', 'Gemini, poi OpenRouter', null),
    ('openrouter', 'OpenRouter, poi Gemini', null),
    ('openrouter_only', 'Solo OpenRouter', null),
  ];

  for (final width in [320.0, 480.0, 700.0, 1200.0]) {
    testWidgets('scelta adattiva senza overflow a $width px', (t) async {
      String? chosen;
      await pumpAt(
        t,
        width,
        AdaptiveChoice<String>(
          minWideWidth: 640,
          options: options,
          selected: 'gemini',
          onChanged: (v) => chosen = v,
        ),
      );
      expect(t.takeException(), isNull);
      final wide = width - 24 >= 640;
      expect(
        find.byType(SegmentedButton<String>),
        wide ? findsOneWidget : findsNothing,
      );
      expect(
        find.byType(RadioListTile<String>),
        wide ? findsNothing : findsNWidgets(3),
      );
      await t.tap(find.text('Solo OpenRouter'));
      await t.pump();
      expect(chosen, 'openrouter_only');
    });

    testWidgets('campo con pulsanti senza overflow a $width px', (t) async {
      await pumpAt(
        t,
        width,
        FieldWithActions(
          field: const TextField(),
          actions: [
            FilledButton(
              onPressed: () {},
              child: const Text('Verifica e salva'),
            ),
            TextButton(onPressed: () {}, child: const Text('Rimuovi')),
          ],
        ),
      );
      expect(t.takeException(), isNull);
      expect(find.text('Verifica e salva'), findsOneWidget);
      expect(find.byType(Row), width - 24 >= 520 ? findsWidgets : findsNothing);
    });
  }

  for (final (width, columns) in [(1600.0, 2), (1000.0, 1), (360.0, 1)]) {
    testWidgets('impostazioni a $width px: $columns colonne, larghezza piena', (
      t,
    ) async {
      t.view.physicalSize = Size(width, 900);
      t.view.devicePixelRatio = 1;
      addTearDown(t.view.reset);
      Widget card(String k) => SizedBox(
        key: ValueKey(k),
        width: double.infinity,
        height: 120,
        child: const Card(),
      );
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SettingsLayout(
              title: const Text('Impostazioni'),
              left: [card('a'), card('b')],
              right: [card('c'), card('d')],
            ),
          ),
        ),
      );
      expect(t.takeException(), isNull);
      final a = t.getRect(find.byKey(const ValueKey('a')));
      final c = t.getRect(find.byKey(const ValueKey('c')));
      if (columns == 2) {
        expect(c.top, a.top, reason: 'colonne affiancate');
        expect(c.left, greaterThan(a.right));
        expect(c.right, closeTo(width - 24, 1), reason: 'fino al bordo destro');
      } else {
        expect(c.top, greaterThan(a.bottom));
        final expected = (width - 48).clamp(0, 1100);
        expect(a.width, closeTo(expected, 1), reason: 'larghezza piena');
      }
    });
  }
}
