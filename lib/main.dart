import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';
import 'package:provider/provider.dart';

import 'app_state.dart';
import 'src/rust/api/app.dart' as api;
import 'src/rust/frb_generated.dart';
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
  await state.load();
  runApp(
    ChangeNotifierProvider.value(value: state, child: const KbaApp()),
  );
}

class KbaApp extends StatelessWidget {
  const KbaApp({super.key});

  @override
  Widget build(BuildContext context) {
    ThemeData theme(Brightness b) => ThemeData(
      colorScheme: ColorScheme.fromSeed(
        seedColor: const Color(0xFF1F5FAD),
        brightness: b,
      ),
      useMaterial3: true,
      visualDensity: VisualDensity.standard,
    );
    return MaterialApp(
      title: 'KnowledgeBaseAssistant',
      debugShowCheckedModeBanner: false,
      theme: theme(Brightness.light),
      darkTheme: theme(Brightness.dark),
      home: const HomePage(),
    );
  }
}
