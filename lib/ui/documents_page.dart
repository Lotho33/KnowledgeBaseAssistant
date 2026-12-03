import 'package:file_selector/file_selector.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../src/rust/api/compile.dart' as compile_api;
import '../src/rust/api/documents.dart' as doc_api;
import 'document_viewer.dart';
import 'widgets.dart';

class DocumentsPage extends StatefulWidget {
  const DocumentsPage({super.key});

  @override
  State<DocumentsPage> createState() => _DocumentsPageState();
}

class _DocumentsPageState extends State<DocumentsPage> {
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
          content: SizedBox(width: 520, child: Text(errors.join('\n\n'))),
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

  Future<void> _recompile(doc_api.DocumentInfo d) async {
    final state = context.read<AppState>();
    final ok = await confirm(
      context,
      title: 'Compilare di nuovo «${d.title}»?',
      message:
          'Il documento viene rielaborato da capo dall\'AI (pagine, tabelle, '
          'immagini e scheda). Consuma richieste del provider.'
          '${d.compileStatus == 'manual' ? ' Le correzioni fatte a mano verranno sostituite.' : ''}',
      action: 'Compila',
    );
    if (!ok) return;
    await compile_api.recompileDocument(
      workspace: state.workspaceId!,
      id: d.id,
    );
    await state.refreshDocuments();
  }

  Future<void> _openFolder() async {
    final state = context.read<AppState>();
    final path = await doc_api.originalsFolder(workspace: state.workspaceId!);
    final ok = await launchUrl(Uri.directory(path));
    if (!ok && mounted) showMessage(context, 'Cartella: $path');
  }

  Future<void> _sync() async {
    final r = await context.read<AppState>().syncOriginals();
    if (!mounted || r == null) return;
    final parts = [
      if (r.added.isNotEmpty) '${r.added.length} aggiunti',
      if (r.updated.isNotEmpty) '${r.updated.length} aggiornati',
      if (r.removed.isNotEmpty) '${r.removed.length} rimossi',
    ];
    showMessage(
      context,
      r.errors.isNotEmpty
          ? 'Problemi con alcuni file:\n${r.errors.join('\n')}'
          : parts.isEmpty
          ? 'La knowledge base è allineata alla cartella dei documenti'
          : 'Documenti ${parts.join(', ')}',
      error: r.errors.isNotEmpty,
    );
  }

  Future<void> _onMenu(doc_api.DocumentInfo d, String action) async {
    final state = context.read<AppState>();
    final ws = state.workspaceId!;
    try {
      switch (action) {
        case 'view':
          await openDocument(context, d.id);
        case 'recompile':
          await _recompile(d);
        case 'original':
          final p = await doc_api.documentOriginalPath(workspace: ws, id: d.id);
          await launchUrl(Uri.file(p));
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
            message:
                'Il documento verrà rimosso dalla knowledge base e il file '
                'eliminato dalla cartella dei documenti originali.',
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
                        'I documenti originali restano intatti nella loro '
                        'cartella; l\'assistente li compila in una knowledge '
                        'base pulita (testo, tabelle, immagini descritte) ed '
                        'è quella che legge. «Base»: regole e procedure, '
                        'lette integralmente a ogni domanda. «Archivio»: '
                        'listini e tabelle, interrogati solo quando servono '
                        'con il valore esatto e la riga di origine.',
                        style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                          color: Theme.of(context).colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 16),
                OutlinedButton.icon(
                  onPressed: _openFolder,
                  icon: const Icon(Icons.folder_open_rounded),
                  label: const Text('Apri cartella documenti'),
                ),
                const SizedBox(width: 8),
                IconButton(
                  tooltip: 'Rileggi la cartella dei documenti',
                  onPressed: _sync,
                  icon: const Icon(Icons.sync_rounded),
                ),
                const SizedBox(width: 8),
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
          if (docs.isNotEmpty) _compileBanner(state),
          const SizedBox(height: 8),
          Expanded(
            child: docs.isEmpty
                ? _empty(context)
                : ListView.separated(
                    padding: const EdgeInsets.fromLTRB(24, 4, 24, 24),
                    itemCount: docs.length,
                    separatorBuilder: (_, _) => const SizedBox(height: 8),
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
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    final unit = d.kind == 'pdf' ? 'pag.' : 'parti';
    final (bg, fg) = switch (d.kind) {
      'pdf' => (const Color(0xFFE5484D), Colors.white),
      'docx' => (const Color(0xFF3E63DD), Colors.white),
      'xlsx' ||
      'xlsm' ||
      'xls' ||
      'ods' ||
      'csv' => (const Color(0xFF30A46C), Colors.white),
      _ => (c.secondaryContainer, c.onSecondaryContainer),
    };
    final about = _aboutLine(d.summary);
    return Card(
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: () => openDocument(context, d.id),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 8, 12),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Container(
                width: 42,
                height: 42,
                decoration: BoxDecoration(
                  color: bg.withValues(alpha: 0.9),
                  borderRadius: BorderRadius.circular(10),
                ),
                child: Icon(kindIcon(d.kind), color: fg, size: 22),
              ),
              const SizedBox(width: 14),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 6,
                            vertical: 1,
                          ),
                          margin: const EdgeInsets.only(right: 8),
                          decoration: BoxDecoration(
                            color: c.surfaceContainerHighest,
                            borderRadius: BorderRadius.circular(6),
                          ),
                          child: Text(
                            'D${d.id}',
                            style: theme.textTheme.labelMedium?.copyWith(
                              fontWeight: FontWeight.w700,
                            ),
                          ),
                        ),
                        Expanded(
                          child: Text(
                            d.title,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.titleSmall?.copyWith(
                              fontWeight: FontWeight.w600,
                            ),
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 4),
                    Text(
                      '${kindLabel(d.kind)} · ${d.pageCount} $unit · '
                      '~${formatTokens(d.tokenEstimate.toInt())} token · '
                      '${d.filename}',
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: c.onSurfaceVariant,
                      ),
                    ),
                    if (about != null) ...[
                      const SizedBox(height: 6),
                      Tooltip(
                        message: d.summary.replaceAll('**', ''),
                        child: Text(
                          about,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall,
                        ),
                      ),
                    ],
                    if (d.compileStatus == 'running' && d.compileTotal > 0) ...[
                      const SizedBox(height: 8),
                      ClipRRect(
                        borderRadius: BorderRadius.circular(4),
                        child: LinearProgressIndicator(
                          value: d.compileDone / d.compileTotal,
                          minHeight: 5,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              const SizedBox(width: 12),
              Column(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  _statusChip(d),
                  const SizedBox(height: 6),
                  Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Tooltip(
                        message: d.pinned
                            ? 'Conoscenza di base: letto integralmente a ogni domanda'
                            : _isTable(d)
                            ? 'Archivio consultabile: le tabelle vengono interrogate solo quando servono, con il valore esatto e la riga di origine'
                            : 'Archivio consultabile: si usano solo le parti pertinenti alla domanda',
                        child: SegmentedButton<bool>(
                          showSelectedIcon: false,
                          style: const ButtonStyle(
                            visualDensity: VisualDensity.compact,
                            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                          ),
                          segments: const [
                            ButtonSegment(
                              value: true,
                              icon: Icon(Icons.auto_stories_outlined, size: 16),
                              label: Text('Base'),
                            ),
                            ButtonSegment(
                              value: false,
                              icon: Icon(Icons.inventory_2_outlined, size: 16),
                              label: Text('Archivio'),
                            ),
                          ],
                          selected: {d.pinned},
                          onSelectionChanged: (v) async {
                            await doc_api.setDocumentPinned(
                              workspace: state.workspaceId!,
                              id: d.id,
                              pinned: v.first,
                            );
                            await state.refreshDocuments();
                          },
                        ),
                      ),
                      PopupMenuButton<String>(
                        onSelected: (a) => _onMenu(d, a),
                        itemBuilder: (_) => const [
                          PopupMenuItem(
                            value: 'view',
                            child: Text('Anteprima (versione compilata)'),
                          ),
                          PopupMenuItem(
                            value: 'original',
                            child: Text('Apri originale'),
                          ),
                          PopupMenuItem(
                            value: 'recompile',
                            child: Text('Compila di nuovo'),
                          ),
                          PopupMenuItem(
                            value: 'rename',
                            child: Text('Rinomina…'),
                          ),
                          PopupMenuItem(
                            value: 'delete',
                            child: Text('Elimina…'),
                          ),
                        ],
                      ),
                    ],
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// Prima riga della scheda («Di cosa tratta: …»), senza Markdown.
  String? _aboutLine(String summary) {
    for (final l in summary.split('\n')) {
      final t = l.replaceAll('**', '').trim();
      if (t.toLowerCase().startsWith('di cosa tratta')) {
        return t.substring(t.indexOf(':') + 1).trim();
      }
    }
    return null;
  }

  static bool _isTable(doc_api.DocumentInfo d) =>
      const ['xlsx', 'xlsm', 'xls', 'ods', 'csv'].contains(d.kind);

  Widget _statusChip(doc_api.DocumentInfo d) {
    final c = Theme.of(context).colorScheme;
    final (
      IconData icon,
      String label,
      Color color,
    ) = switch (d.compileStatus) {
      'done' => (Icons.verified_rounded, 'Compilato', const Color(0xFF30A46C)),
      'review' => (
        Icons.rule_rounded,
        'Compilato, da verificare',
        const Color(0xFFE5A50A),
      ),
      'running' => (
        Icons.autorenew_rounded,
        d.compileTotal > 0
            ? 'Compilazione ${d.compileDone}/${d.compileTotal}'
            : 'Compilazione…',
        c.primary,
      ),
      'error' => (Icons.error_outline_rounded, 'Errore', c.error),
      'manual' => (Icons.edit_note_rounded, 'Corretto a mano', c.tertiary),
      _ => (Icons.schedule_rounded, 'In coda', c.onSurfaceVariant),
    };
    final note = [
      if (d.compileNote.isNotEmpty) d.compileNote,
      if (d.compileStatus == 'pending' && d.warnings.isNotEmpty)
        'Estrazione: ${d.warnings.join('; ')}',
    ].join('\n');
    final chip = Container(
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.14),
        borderRadius: BorderRadius.circular(999),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 14, color: color),
          const SizedBox(width: 5),
          Text(
            label,
            style: Theme.of(context).textTheme.labelSmall
                ?.copyWith(color: color, fontWeight: FontWeight.w600),
          ),
        ],
      ),
    );
    return note.isEmpty ? chip : Tooltip(message: note, child: chip);
  }

  /// Riquadro con lo stato della compilazione della knowledge base.
  Widget _compileBanner(AppState state) {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    final st = state.compile;
    final docs = state.documents;
    final pending = docs
        .where(
          (d) => d.compileStatus == 'pending' || d.compileStatus == 'running',
        )
        .length;
    final review = docs.where((d) => d.compileStatus == 'review').length;
    final errors = docs.where((d) => d.compileStatus == 'error').length;
    final compiled = docs.length - pending - errors;

    late final IconData icon;
    late final String title;
    String detail = '';
    Widget? action;
    double? progress;
    if (st != null && st.paused) {
      icon = Icons.pause_circle_outline_rounded;
      title = 'Compilazione in pausa';
      detail = '$pending documenti in attesa.';
      action = FilledButton.tonalIcon(
        onPressed: () => compile_api.setCompilationPaused(paused: false),
        icon: const Icon(Icons.play_arrow_rounded),
        label: const Text('Riprendi'),
      );
    } else if (st != null && st.waitingUntil != null && pending > 0) {
      icon = Icons.hourglass_top_rounded;
      title = 'Compilazione in attesa';
      detail = st.message;
      action = TextButton(
        onPressed: compile_api.retryCompilationNow,
        child: const Text('Riprova ora'),
      );
    } else if (st != null && st.active) {
      icon = Icons.auto_awesome_rounded;
      title =
          'Compilo la knowledge base · $compiled di ${docs.length} documenti pronti';
      detail = st.message;
      progress = st.total > 0 ? st.done / st.total : null;
      action = TextButton.icon(
        onPressed: () => compile_api.setCompilationPaused(paused: true),
        icon: const Icon(Icons.pause_rounded),
        label: const Text('Pausa'),
      );
    } else if (pending > 0) {
      icon = Icons.schedule_rounded;
      title = '$pending documenti da compilare';
      detail = st?.message.isNotEmpty == true
          ? st!.message
          : 'La compilazione parte a breve.';
    } else {
      icon = Icons.verified_rounded;
      title = 'Knowledge base compilata';
      detail = [
        '${docs.length} documenti pronti',
        if (review > 0) '$review da verificare (vedi le note sui documenti)',
        if (errors > 0) '$errors con errori',
      ].join(' · ');
    }
    return Padding(
      padding: const EdgeInsets.fromLTRB(24, 8, 24, 4),
      child: Card(
        color: c.primaryContainer.withValues(alpha: 0.35),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 12, 12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Icon(icon, color: c.primary),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(title, style: theme.textTheme.titleSmall),
                        if (detail.isNotEmpty)
                          Text(
                            detail,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: c.onSurfaceVariant,
                            ),
                          ),
                      ],
                    ),
                  ),
                  ?action,
                ],
              ),
              if (st != null && st.active) ...[
                const SizedBox(height: 10),
                ClipRRect(
                  borderRadius: BorderRadius.circular(4),
                  child: LinearProgressIndicator(value: progress, minHeight: 5),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
