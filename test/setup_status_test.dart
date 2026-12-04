import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/src/rust/api/settings.dart';
import 'package:knowledge_base_assistant/ui/settings_page.dart';
import 'package:material_ui/material_ui.dart';

Future<void> pump(WidgetTester t, Widget w, {double width = 800}) async {
  t.view.physicalSize = Size(width, 700);
  t.view.devicePixelRatio = 1;
  addTearDown(t.view.reset);
  await t.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Padding(padding: const EdgeInsets.all(12), child: w),
      ),
    ),
  );
}

void main() {
  testWidgets('nessun servizio: spiega e propone OpenRouter', (t) async {
    var connect = 0;
    await pump(
      t,
      SetupStatus(
        hasService: false,
        loading: false,
        model: null,
        openRouter: null,
        onConnectOpenRouter: () => connect++,
        onUseGemini: () {},
      ),
      width: 360,
    );
    expect(t.takeException(), isNull);
    expect(find.textContaining('Non ancora pronto'), findsOneWidget);
    await t.tap(find.text('Collega OpenRouter (consigliato)'));
    expect(connect, 1);
  });

  testWidgets('pronto: modello e domande rimaste', (t) async {
    await pump(
      t,
      SetupStatus(
        hasService: true,
        loading: false,
        model: 'Nemotron 3 Ultra 550B · gratuito',
        openRouter: const OpenRouterStatus(
          used: 131,
          limit: 1000,
          remaining: 869,
        ),
        onConnectOpenRouter: () {},
        onUseGemini: () {},
      ),
    );
    expect(
      find.text('Pronto. Le risposte usano Nemotron 3 Ultra 550B · gratuito.'),
      findsOneWidget,
    );
    expect(find.text('Domande gratuite rimaste oggi: 869 su 1000.'), findsOne);
    expect(find.textContaining('ricarica'), findsNothing);
  });

  testWidgets('senza ricarica: avviso e guida', (t) async {
    var connect = 0;
    await pump(
      t,
      SetupStatus(
        hasService: true,
        loading: false,
        model: 'Nemotron 3 Ultra 550B · gratuito',
        openRouter: const OpenRouterStatus(used: 1, limit: 50, remaining: 49),
        onConnectOpenRouter: () => connect++,
        onUseGemini: () {},
      ),
    );
    expect(find.textContaining('ricarica di OpenRouter non risulta'), findsOne);
    await t.tap(find.text('Apri la guida'));
    expect(connect, 1);
  });
}
