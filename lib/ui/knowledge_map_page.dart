import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../app_state.dart';
import '../src/rust/api/documents.dart' as doc_api;
import 'document_viewer.dart';

/// Mappa della conoscenza: documenti e loro struttura, come li vede il modello.
class KnowledgeMapPage extends StatefulWidget {
  const KnowledgeMapPage({super.key});

  @override
  State<KnowledgeMapPage> createState() => _KnowledgeMapPageState();
}

class _KnowledgeMapPageState extends State<KnowledgeMapPage> {
  String? _map;
  int _docsVersion = -1;

  Future<void> _load(AppState state) async {
    final m = await doc_api.knowledgeMap(workspace: state.workspaceId!);
    if (mounted) setState(() => _map = m);
  }

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    // Ricarica quando cambia l'elenco dei documenti.
    final version = Object.hashAll(
      state.documents.map(
        (d) => '${d.id}${d.title}${d.pinned}${d.tokenEstimate}',
      ),
    );
    if (version != _docsVersion) {
      _docsVersion = version;
      _load(state);
    }
    final lines = (_map ?? '').split('\n').where((l) => l.trim().isNotEmpty);
    final docLine = RegExp(r'^- D(\d+) — (.*)$');
    return ListView(
      padding: const EdgeInsets.all(24),
      children: [
        Text(
          'Mappa della conoscenza',
          style: Theme.of(context).textTheme.headlineSmall,
        ),
        const SizedBox(height: 4),
        const Text(
          'Indice di documenti e sezioni che il modello riceve prima dei testi: '
          'lo usa per orientarsi e scegliere le fonti. Se un titolo manca o è '
          'sbagliato, correggi il testo del documento dall\'anteprima.',
        ),
        const SizedBox(height: 16),
        if (_map == null) const LinearProgressIndicator(),
        for (final l in lines)
          if (docLine.firstMatch(l) case final m?)
            Padding(
              padding: const EdgeInsets.only(top: 16, bottom: 4),
              child: InkWell(
                onTap: () => openDocument(context, int.parse(m.group(1)!)),
                child: Text(
                  'D${m.group(1)} — ${m.group(2)}',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
              ),
            )
          else
            Padding(
              padding: EdgeInsets.only(
                left: (l.length - l.trimLeft().length) * 6.0,
                top: 2,
              ),
              child: Text(l.trim()),
            ),
      ],
    );
  }
}
