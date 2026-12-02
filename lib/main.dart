import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';
import 'package:provider/provider.dart';

import 'app_state.dart';
import 'src/rust/api/app.dart' as api;
import 'src/rust/frb_generated.dart';
import 'theme.dart';
import 'ui/home.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  await RustLib.init();

  // KBA_DATA_DIR separa i dati di sviluppo/test (es. documenti reali di un
  // cliente) da quelli dell'installazione normale.
  final dataDir =
      Platform.environment['KBA_DATA_DIR'] ??
      (await getApplicationSupportDirectory()).path;
  await api.initApp(dataDir: dataDir);

  final state = AppState(dataDir: dataDir);
  try {
    await state.load();
  } catch (e) {
    // La finestra si apre comunque: i dati vengono ricaricati ai giri
    // successivi e gli errori compaiono nelle singole pagine.
    debugPrint('Caricamento iniziale non riuscito: $e');
  }
  runApp(ChangeNotifierProvider.value(value: state, child: const KbaApp()));
}

class KbaApp extends StatelessWidget {
  const KbaApp({super.key});

  @override
  Widget build(BuildContext context) {
    final mode = context.select<AppState, ThemeMode>((s) => s.themeMode);
    return MaterialApp(
      title: 'KnowledgeBaseAssistant',
      debugShowCheckedModeBanner: false,
      theme: _light,
      darkTheme: _dark,
      themeMode: mode,
      themeAnimationDuration: const Duration(milliseconds: 180),
      home: const HomePage(),
    );
  }
}

final _light = buildTheme(Brightness.light);
final _dark = buildTheme(Brightness.dark);
