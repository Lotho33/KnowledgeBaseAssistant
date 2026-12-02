import 'package:file_selector/file_selector.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../app_state.dart';
import '../src/rust/api/documents.dart' as doc_api;
import 'document_viewer.dart';
import 'widgets.dart';

class DocumentsPage extends StatefulWidget {
  const DocumentsPage({super.key});

  @override
  State<DocumentsPage> createState() => _DocumentsPageState();
}

class _DocumentsPageState extends State<DocumentsPage> {
  final Set<int> _converting = {};

  Future<void> _add() async {
    final state = context.read<AppState>();
    final files = await openFiles(
      acceptedTypeGroups: [
        XTypeGroup(
          label: 'Documenti',
          extensions: doc_api.supportedExtensions(),
        ),
      ],
    );
    if (files.isEmpty) return;
    final errors = await state.importFiles(files.map((f) => f.path).toList());
    if (!mounted) return;
    if (errors.isEmpty) {
      showMessage(
        context,
        files.length == 1
            ? 'Documento importato'
            : '${files.length} documenti importati',
      );
    } else {
      showDialog<void>(
        context: context,
        builder: (ctx) => AlertDialog(
          title: const Text('Alcuni file non sono stati importati'),
          content: SizedBox(
            width: 520,
            child: Text(errors.join('\n\n')),
          ),
          actions: [
            FilledButton(
              onPressed: () => Navigator.pop(ctx),
              child: const Text('OK'),
            ),
          ],
        ),
      );
    }
  }

  Future<void> _convertWithAi(doc_api.DocumentInfo d) async {
    final state = context.read<AppState>();
    final ok = await confirm(
      context,
      title: 'Convertire «${d.title}» con l\'AI?',
      message:
          'Il PDF viene inviato al modello, che lo legge come una persona '
          '(immagini, schemi e screenshot compresi) e lo riscrive in testo '
          'strutturato. Utile per documenti con molte immagini o con testo '
          'estratto male. Può richiedere qualche minuto e consuma quota del '
          'provider.',
      action: 'Converti',
    );
    if (!ok) return;
    setState(() => _converting.add(d.id));
    try {
      await doc_api.convertDocumentWithAi(
        workspace: state.workspaceId!,
        id: d.id,
      );
      await state.refreshDocuments();
      if (mounted) showMessage(context, '«${d.title}» convertito con l\'AI');
    } catch (e) {
      if (mounted) showMessage(context, errorText(e), error: true);
    } finally {
      if (mounted) setState(() => _converting.remove(d.id));
    }
  }

  Future<void> _onMenu(doc_api.DocumentInfo d, String action) async {
    final state = context.read<AppState>();
    final ws = state.workspaceId!;
    try {
      switch (action) {
        case 'view':
          await openDocument(context, d.id);
        case 'ai':
          await _convertWithAi(d);
        case 'rename':
          final t = await promptText(
            context,
            title: 'Rinomina documento',
            label: 'Titolo',
            initial: d.title,
          );
          if (t != null && t.trim().isNotEmpty) {
            await doc_api.renameDocument(workspace: ws, id: d.id, title: t);
            await state.refreshDocuments();
          }
        case 'delete':
          final ok = await confirm(
            context,
            title: 'Eliminare «${d.title}»?',
            message: 'Il documento verrà rimosso dalla knowledge base.',
            action: 'Elimina',
          );
          if (ok) {
            await doc_api.deleteDocument(workspace: ws, id: d.id);
            await state.refreshDocuments();
          }
      }
    } catch (e) {
      if (mounted) showMessage(context, errorText(e), error: true);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final docs = state.documents;
    return Scaffold(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(24, 20, 24, 8),
            child: Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        'Documenti',
                        style: Theme.of(context).textTheme.headlineSmall,
                      ),
                      const SizedBox(height: 4),
                      Text(
                        'I documenti «sempre nel contesto» vengono letti '
                        'integralmente dal modello a ogni domanda; gli altri '
                        'vengono consultati tramite ricerca.',
                        style: Theme.of(context).textTheme.bodyMedium,
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 16),
                FilledButton.icon(
                  onPressed: state.importing == null ? _add : null,
                  icon: const Icon(Icons.add),
                  label: const Text('Aggiungi documenti'),
                ),
              ],
            ),
          ),
          if (state.importing != null)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 8),
              child: Row(
                children: [
                  const SizedBox(
                    width: 18,
                    height: 18,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  ),
                  const SizedBox(width: 12),
                  Expanded(child: Text('Importo ${state.importing}…')),
                ],
              ),
            ),
          const Divider(),
          Expanded(
            child: docs.isEmpty
                ? _empty(context)
                : ListView.separated(
                    padding: const EdgeInsets.symmetric(horizontal: 16),
                    itemCount: docs.length,
                    separatorBuilder: (_, _) => const Divider(height: 1),
                    itemBuilder: (_, i) => _tile(docs[i]),
                  ),
          ),
        ],
      ),
    );
  }

  Widget _empty(BuildContext context) => Center(
    child: Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(
          Icons.upload_file,
          size: 64,
          color: Theme.of(context).colorScheme.primary,
        ),
        const SizedBox(height: 16),
        const Text('Nessun documento in questa knowledge base.'),
        const SizedBox(height: 4),
        Text(
          'Formati supportati: ${doc_api.supportedExtensions().join(', ')}',
          style: Theme.of(context).textTheme.bodySmall,
        ),
        const SizedBox(height: 16),
        FilledButton.icon(
          onPressed: _add,
          icon: const Icon(Icons.add),
          label: const Text('Aggiungi documenti'),
        ),
      ],
    ),
  );

  Widget _tile(doc_api.DocumentInfo d) {
    final state = context.read<AppState>();
    final converting = _converting.contains(d.id);
    final unit = d.kind == 'pdf' ? 'pag.' : 'parti';
    return ListTile(
      leading: Icon(kindIcon(d.kind), size: 32),
      title: Text('D${d.id} — ${d.title}'),
      subtitle: Text(
        '${kindLabel(d.kind)} · ${d.pageCount} $unit · '
        '~${formatTokens(d.tokenEstimate.toInt())} token'
        '${d.conversion == 'ai' ? ' · convertito con AI' : ''}'
        '${d.conversion == 'manual' ? ' · corretto a mano' : ''}',
      ),
      onTap: () => openDocument(context, d.id),
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (d.warnings.isNotEmpty)
            Tooltip(
              message: d.warnings.join('\n'),
              child: Icon(
                Icons.warning_amber,
                color: Theme.of(context).colorScheme.tertiary,
              ),
            ),
          if (converting)
            const Padding(
              padding: EdgeInsets.symmetric(horizontal: 12),
              child: SizedBox(
                width: 18,
                height: 18,
                child: CircularProgressIndicator(strokeWidth: 2),
              ),
            ),
          const SizedBox(width: 8),
          Tooltip(
            message: 'Sempre nel contesto',
            child: Switch(
              value: d.pinned,
              onChanged: (v) async {
                await doc_api.setDocumentPinned(
                  workspace: state.workspaceId!,
                  id: d.id,
                  pinned: v,
                );
                await state.refreshDocuments();
              },
            ),
          ),
          PopupMenuButton<String>(
            onSelected: (a) => _onMenu(d, a),
            itemBuilder: (_) => [
              const PopupMenuItem(value: 'view', child: Text('Anteprima')),
              if (d.kind == 'pdf')
                PopupMenuItem(
                  value: 'ai',
                  enabled: !converting,
                  child: const Text('Converti con AI (immagini, scansioni)'),
                ),
              const PopupMenuItem(value: 'rename', child: Text('Rinomina…')),
              const PopupMenuItem(value: 'delete', child: Text('Elimina…')),
            ],
          ),
        ],
      ),
    );
  }
}
