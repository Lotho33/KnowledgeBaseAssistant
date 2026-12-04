import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/src/rust/api/settings.dart';
import 'package:knowledge_base_assistant/ui/openrouter_guide.dart';
import 'package:material_ui/material_ui.dart';

OpenRouterStatus status(int limit) =>
    OpenRouterStatus(used: 3, limit: limit, remaining: limit - 3);

Future<bool?> openGuide(
  WidgetTester t,
  Future<OpenRouterStatus> Function(String) save, {
  List<String>? opened,
  double width = 1000,
}) async {
  t.view.physicalSize = Size(width, 1000);
  t.view.devicePixelRatio = 1;
  addTearDown(t.view.reset);
  bool? result;
  await t.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              result = await showDialog<bool>(
                context: context,
                builder: (_) => OpenRouterGuide(
                  saveKey: save,
                  openUrl: (u) async => opened?.add(u),
                ),
              );
            },
            child: const Text('apri'),
          ),
        ),
      ),
    ),
  );
  await t.tap(find.text('apri'));
  await t.pumpAndSettle();
  return result;
}

void main() {
  for (final width in [400.0, 1000.0]) {
    testWidgets('quattro passi con i link giusti a $width px', (t) async {
      final opened = <String>[];
      await openGuide(
        t,
        (_) async => status(1000),
        opened: opened,
        width: width,
      );
      expect(t.takeException(), isNull);
      for (final s in [
        'Crea l\'account',
        'Ricarica 10 € (una volta sola)',
        'Permetti i modelli gratuiti',
        'Crea la chiave e incollala qui',
      ]) {
        expect(find.text(s), findsOneWidget);
      }
      await t.ensureVisible(find.text('Apri la pagina dei crediti'));
      await t.tap(find.text('Apri la pagina dei crediti'));
      await t.ensureVisible(find.text('Apri le impostazioni privacy'));
      await t.tap(find.text('Apri le impostazioni privacy'));
      expect(opened, [openRouterCreditsUrl, openRouterPrivacyUrl]);
    });
  }

  testWidgets('chiave vuota o con spazi: errore senza chiamare il servizio', (
    t,
  ) async {
    var calls = 0;
    await openGuide(t, (_) async {
      calls++;
      return status(1000);
    });
    await t.enterText(find.byType(TextField), 'sk-or- con spazi');
    await t.tap(find.text('Verifica e salva'));
    await t.pump();
    expect(find.textContaining('chiave intera'), findsOneWidget);
    expect(calls, 0);
  });

  testWidgets('chiave valida ma senza ricarica: avviso, resta aperta', (
    t,
  ) async {
    await openGuide(t, (_) async => status(50));
    await t.enterText(find.byType(TextField), 'sk-or-v1-prova');
    await t.tap(find.text('Verifica e salva'));
    await t.pumpAndSettle();
    expect(find.textContaining('solo 50 richieste'), findsOneWidget);
    expect(find.text('Chiudi'), findsOneWidget);
  });

  testWidgets('chiave con ricarica: si chiude', (t) async {
    String? saved;
    await openGuide(t, (k) async {
      saved = k;
      return status(1000);
    });
    await t.enterText(find.byType(TextField), '  sk-or-v1-prova  ');
    await t.tap(find.text('Verifica e salva'));
    await t.pumpAndSettle();
    expect(saved, 'sk-or-v1-prova');
    expect(find.text('Collega OpenRouter'), findsNothing);
  });
}
