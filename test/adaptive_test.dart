import 'package:flutter_test/flutter_test.dart';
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
      expect(find.byType(SegmentedButton<String>), wide ? findsOneWidget : findsNothing);
      expect(find.byType(RadioListTile<String>), wide ? findsNothing : findsNWidgets(3));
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
            FilledButton(onPressed: () {}, child: const Text('Verifica e salva')),
            TextButton(onPressed: () {}, child: const Text('Rimuovi')),
          ],
        ),
      );
      expect(t.takeException(), isNull);
      expect(find.text('Verifica e salva'), findsOneWidget);
      expect(find.byType(Row), width - 24 >= 520 ? findsWidgets : findsNothing);
    });
  }
}
