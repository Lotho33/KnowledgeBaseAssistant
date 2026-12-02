import 'package:flutter_test/flutter_test.dart';
import 'package:knowledge_base_assistant/ui/api_key_wizard.dart';
import 'package:material_ui/material_ui.dart';

void main() {
  testWidgets('la guida alla chiave percorre tutti i passi', (tester) async {
    tester.view.physicalSize = const Size(1400, 1000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);

    await tester.pumpWidget(
      const MaterialApp(home: Scaffold(body: ApiKeyWizard())),
    );
    expect(find.text('Collega l\'assistente a Google Gemini'), findsOneWidget);
    expect(find.textContaining('Riservatezza'), findsOneWidget);

    await tester.tap(find.text('Iniziamo'));
    await tester.pump();
    expect(find.text('Apri Google AI Studio'), findsOneWidget);

    await tester.tap(find.text('Ho effettuato l\'accesso'));
    await tester.pump();
    expect(find.textContaining('Create API key'), findsWidgets);

    await tester.tap(find.text('Ho copiato la chiave'));
    await tester.pump();
    expect(find.text('Incolla dagli appunti'), findsOneWidget);

    // Verifica senza chiave: messaggio d'aiuto, nessuna chiamata a Rust.
    await tester.tap(find.text('Verifica e salva'));
    await tester.pump();
    expect(find.text('Incolla prima la chiave.'), findsOneWidget);

    // Testo che non è una chiave.
    await tester.enterText(find.byType(TextField), 'ciao come stai');
    await tester.tap(find.text('Verifica e salva'));
    await tester.pump();
    expect(find.textContaining('Non sembra una chiave'), findsOneWidget);

    await tester.tap(find.text('Indietro'));
    await tester.pump();
    expect(find.text('Ho copiato la chiave'), findsOneWidget);
  });
}
