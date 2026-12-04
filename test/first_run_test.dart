import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/ui/first_run.dart';
import 'package:material_ui/material_ui.dart';

class Fake {
  bool kb = false;
  bool service = false;
  FirstRunResult? result;
  bool closed = false;
}

Future<Fake> open(WidgetTester t, Fake f, {double width = 1000}) async {
  t.view.physicalSize = Size(width, 900);
  t.view.devicePixelRatio = 1;
  addTearDown(t.view.reset);
  await t.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              f.result = await showDialog<FirstRunResult>(
                context: context,
                builder: (_) => FirstRunWizard(
                  hasKnowledgeBase: () => f.kb,
                  hasService: () => f.service,
                  importKba: () async => f.kb = true,
                  connectOpenRouter: () async => f.service = true,
                  useGemini: () async => false,
                ),
              );
              f.closed = true;
            },
            child: const Text('apri'),
          ),
        ),
      ),
    ),
  );
  await t.tap(find.text('apri'));
  await t.pumpAndSettle();
  return f;
}

void main() {
  for (final width in [400.0, 1000.0]) {
    testWidgets('percorso completo a $width px', (t) async {
      final f = await open(t, Fake(), width: width);
      expect(t.takeException(), isNull);
      await t.ensureVisible(find.text('Scegli il file .kba'));
      await t.pumpAndSettle();
      await t.tap(find.text('Scegli il file .kba'));
      await t.pumpAndSettle();
      expect(f.kb, isTrue);
      expect(find.text('Apri la guida').hitTestable(), findsOneWidget);
      await t.ensureVisible(find.text('Apri la guida'));
      await t.pumpAndSettle();
      await t.tap(find.text('Apri la guida'));
      await t.pumpAndSettle();
      expect(f.service, isTrue);
      await t.ensureVisible(find.byType(TextField));
      await t.pumpAndSettle();
      await t.enterText(find.byType(TextField), '  Come si fa un reso?  ');
      await t.ensureVisible(find.text('Chiedi'));
      await t.pumpAndSettle();
      await t.tap(find.text('Chiedi'));
      await t.pumpAndSettle();
      expect(f.closed, isTrue);
      expect(f.result?.question, 'Come si fa un reso?');
      expect(t.takeException(), isNull);
    });
  }

  testWidgets('con tutto pronto parte dalla domanda di prova', (t) async {
    await open(
      t,
      Fake()
        ..kb = true
        ..service = true,
    );
    expect(find.text(exampleQuestion), findsOneWidget);
    expect(find.text('Chiedi').hitTestable(), findsOneWidget);
  });

  testWidgets('senza servizio non si può chiedere; «Più tardi» chiude', (
    t,
  ) async {
    final f = await open(t, Fake()..kb = true);
    // Parte dal passo 2.
    expect(find.text('Apri la guida').hitTestable(), findsOneWidget);
    await t.tap(find.text('Fai una domanda di prova'));
    await t.pumpAndSettle();
    expect(find.text('Chiedi').hitTestable(), findsNothing);
    await t.tap(find.text('Più tardi'));
    await t.pumpAndSettle();
    expect(f.closed, isTrue);
    expect(f.result?.question, isNull);
  });
}
