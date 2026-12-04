import 'dart:async';
import 'dart:io';

import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart' show errorText;
import '../src/rust/api/update.dart' as update_api;
import '../theme.dart';

/// Finestra dell'aggiornamento: novità, poi download verificato e
/// installazione (Windows) oppure link alla pagina di download (Linux).
Future<void> showUpdateDialog(
  BuildContext context,
  update_api.UpdateInfo info,
) {
  return showDialog<void>(
    context: context,
    barrierDismissible: false,
    builder: (_) => UpdateDialog(
      info: info,
      download: update_api.downloadUpdate,
      install: (path) async {
        await update_api.installUpdate(path: path);
        // La nuova versione è già avviata (o l'installer la riavvierà).
        exit(0);
      },
      openPage: (url) => launchUrl(Uri.parse(url)),
    ),
  );
}

class UpdateDialog extends StatefulWidget {
  const UpdateDialog({
    super.key,
    required this.info,
    required this.download,
    required this.install,
    required this.openPage,
  });

  final update_api.UpdateInfo info;
  final Stream<update_api.UpdateProgress> Function() download;
  final Future<void> Function(String path) install;
  final Future<void> Function(String url) openPage;

  @override
  State<UpdateDialog> createState() => _UpdateDialogState();
}

class _UpdateDialogState extends State<UpdateDialog> {
  double? _progress;
  String? _error;
  bool _installing = false;
  StreamSubscription<update_api.UpdateProgress>? _sub;

  @override
  void dispose() {
    _sub?.cancel();
    super.dispose();
  }

  void _start() {
    setState(() {
      _progress = 0;
      _error = null;
    });
    _sub = widget.download().listen(
      (p) async {
        if (!mounted) return;
        if (p.path != null) {
          setState(() => _installing = true);
          try {
            await widget.install(p.path!);
          } catch (e) {
            if (mounted) {
              setState(() {
                _installing = false;
                _progress = null;
                _error = errorText(e);
              });
            }
          }
          return;
        }
        final total = p.total.toInt();
        setState(() => _progress = total > 0 ? p.done.toInt() / total : null);
      },
      onError: (Object e) {
        if (mounted) {
          setState(() {
            _progress = null;
            _error = errorText(e);
          });
        }
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final info = widget.info;
    final busy = _progress != null || _installing;
    final mb = info.assetSize.toInt() / (1024 * 1024);
    return AlertDialog(
      title: Text('Nuova versione ${info.latest}'),
      content: SizedBox(
        width: 520,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Versione installata: ${info.current}.'),
              const SizedBox(height: 4),
              Text(
                'Documenti, conversazioni e impostazioni restano come sono: '
                'si aggiorna solo il programma.',
                style: theme.textTheme.bodySmall,
              ),
              if (info.notes.trim().isNotEmpty) ...[
                const SizedBox(height: 16),
                Text('Novità', style: theme.textTheme.titleSmall),
                const SizedBox(height: 6),
                MarkdownBody(
                  data: info.notes,
                  styleSheet: markdownStyle(theme),
                ),
              ],
              if (busy) ...[
                const SizedBox(height: 20),
                LinearProgressIndicator(value: _installing ? null : _progress),
                const SizedBox(height: 8),
                Text(
                  _installing
                      ? 'Installazione: l\'app si chiude e si riapre da sola…'
                      : 'Scarico e verifico l\'aggiornamento'
                            '${mb > 0 ? ' (${mb.toStringAsFixed(0)} MB)' : ''}…',
                  style: theme.textTheme.bodySmall,
                ),
              ],
              if (_error != null) ...[
                const SizedBox(height: 16),
                Text(_error!, style: TextStyle(color: theme.colorScheme.error)),
              ],
              if (!info.canInstall) ...[
                const SizedBox(height: 16),
                const Text(
                  'Su questo sistema l\'aggiornamento si scarica dalla pagina '
                  'della versione.',
                ),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: busy ? null : () => Navigator.pop(context),
          child: const Text('Più tardi'),
        ),
        if (info.canInstall)
          FilledButton.icon(
            onPressed: busy ? null : _start,
            icon: const Icon(Icons.system_update_alt_rounded, size: 18),
            label: Text(_error == null ? 'Aggiorna ora' : 'Riprova'),
          )
        else
          FilledButton.icon(
            onPressed: () => widget.openPage(info.pageUrl),
            icon: const Icon(Icons.open_in_new, size: 16),
            label: const Text('Apri la pagina di download'),
          ),
      ],
    );
  }
}
