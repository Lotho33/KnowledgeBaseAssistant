import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/src/rust/api/update.dart';
import 'package:knowledge_base_assistant/ui/update_dialog.dart';
import 'package:material_ui/material_ui.dart';

UpdateInfo info({bool canInstall = true}) => UpdateInfo(
  current: '1.0.0',
  latest: '1.1.0',
  notes: '- Immagini nelle risposte',
  pageUrl: 'https://example.com/v1.1.0',
  assetName: 'KnowledgeBaseAssistant-Setup-1.1.0.exe',
  assetSize: 30 * 1024 * 1024,
  canInstall: canInstall,
);

Future<void> pump(WidgetTester t, Widget dialog) async {
  t.view.physicalSize = const Size(900, 800);
  t.view.devicePixelRatio = 1;
  addTearDown(t.view.reset);
  await t.pumpWidget(MaterialApp(home: Scaffold(body: dialog)));
}

void main() {
  testWidgets('scarica, mostra il progresso e avvia l\'installer', (t) async {
    final ctrl = StreamController<UpdateProgress>();
    String? installed;
    await pump(
      t,
      UpdateDialog(
        info: info(),
        download: () => ctrl.stream,
        install: (p) async => installed = p,
        openPage: (_) async {},
      ),
    );
    expect(find.text('Nuova versione 1.1.0'), findsOneWidget);
    expect(find.text('Versione installata: 1.0.0.'), findsOneWidget);
    expect(find.text('Immagini nelle risposte'), findsOneWidget);

    await t.tap(find.text('Aggiorna ora'));
    await t.pump();
    ctrl.add(UpdateProgress(done: 15, total: 30));
    await t.pump();
    final bar = t.widget<LinearProgressIndicator>(
      find.byType(LinearProgressIndicator),
    );
    expect(bar.value, 0.5);
    expect(find.textContaining('30 MB'), findsOneWidget);

    ctrl.add(UpdateProgress(done: 30, total: 30, path: '/tmp/setup.exe'));
    await t.pump();
    await t.pump();
    expect(installed, '/tmp/setup.exe');
    expect(find.textContaining('si riapre da sola'), findsOneWidget);
    await ctrl.close();
  });

  testWidgets('errore di verifica: messaggio e pulsante Riprova', (t) async {
    final ctrl = StreamController<UpdateProgress>();
    await pump(
      t,
      UpdateDialog(
        info: info(),
        download: () => ctrl.stream,
        install: (_) async {},
        openPage: (_) async {},
      ),
    );
    await t.tap(find.text('Aggiorna ora'));
    await t.pump();
    ctrl.addError('impronta non corrispondente');
    await t.pump();
    expect(find.textContaining('impronta non corrispondente'), findsOneWidget);
    expect(find.text('Riprova'), findsOneWidget);
    await ctrl.close();
  });

  testWidgets('senza installazione automatica apre la pagina', (t) async {
    String? opened;
    await pump(
      t,
      UpdateDialog(
        info: info(canInstall: false),
        download: () => const Stream.empty(),
        install: (_) async {},
        openPage: (u) async => opened = u,
      ),
    );
    expect(find.text('Aggiorna ora'), findsNothing);
    await t.tap(find.text('Apri la pagina di download'));
    expect(opened, 'https://example.com/v1.1.0');
  });
}
