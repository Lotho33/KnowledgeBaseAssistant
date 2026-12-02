import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../src/rust/api/settings.dart' as settings_api;

const openRouterKeysUrl = 'https://openrouter.ai/settings/keys';
const openRouterPrivacyUrl = 'https://openrouter.ai/settings/privacy';

/// Guida (con campo per incollare) per la chiave OpenRouter di riserva.
/// Restituisce true se la chiave è stata salvata.
Future<bool> showOpenRouterGuide(BuildContext context) async {
  final state = context.read<AppState>();
  final r = await showDialog<bool>(
    context: context,
    builder: (_) => ChangeNotifierProvider.value(
      value: state,
      child: const OpenRouterGuide(),
    ),
  );
  return r ?? false;
}

class OpenRouterGuide extends StatefulWidget {
  const OpenRouterGuide({super.key});

  @override
  State<OpenRouterGuide> createState() => _OpenRouterGuideState();
}

class _OpenRouterGuideState extends State<OpenRouterGuide> {
  final _key = TextEditingController();
  bool _checking = false;
  String? _error;

  Future<void> _paste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    setState(() => _key.text = data?.text?.trim() ?? '');
  }

  Future<void> _save() async {
    final key = _key.text.trim();
    if (key.isEmpty || key.contains(' ')) {
      setState(
        () => _error =
            'Incolla la chiave intera (un unico codice, '
            'di solito inizia con "sk-or-").',
      );
      return;
    }
    setState(() {
      _checking = true;
      _error = null;
    });
    try {
      final s = await settings_api.setOpenrouterKey(key: key);
      if (!mounted) return;
      await context.read<AppState>().refreshSettings();
      if (!mounted) return;
      Navigator.pop(context, true);
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            'Chiave OpenRouter salvata: ${s.remaining} richieste gratuite '
            'disponibili oggi.',
          ),
        ),
      );
    } catch (e) {
      setState(() => _error = errorText(e));
    } finally {
      if (mounted) setState(() => _checking = false);
    }
  }

  Widget _point(int n, Widget child) => Padding(
    padding: const EdgeInsets.only(bottom: 12),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        CircleAvatar(
          radius: 11,
          child: Text('$n', style: const TextStyle(fontSize: 11)),
        ),
        const SizedBox(width: 10),
        Expanded(child: child),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return AlertDialog(
      title: const Text('Riserva gratuita: OpenRouter'),
      content: SizedBox(
        width: 680,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'OpenRouter dà accesso a modelli di intelligenza artificiale '
                'gratuiti. L\'assistente li usa solo quando Gemini ha esaurito '
                'le richieste del giorno o è sovraccarico, così puoi continuare '
                'a fare domande.',
              ),
              const SizedBox(height: 16),
              _point(
                1,
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Text(
                      'Apri la pagina delle chiavi di OpenRouter e accedi '
                      '(«Sign in»: va bene anche l\'account Google).',
                    ),
                    const SizedBox(height: 6),
                    FilledButton.icon(
                      onPressed: () => launchUrl(Uri.parse(openRouterKeysUrl)),
                      icon: const Icon(Icons.open_in_new),
                      label: const Text('Apri OpenRouter'),
                    ),
                  ],
                ),
              ),
              _point(
                2,
                const Text(
                  'Premi «Create API Key» (o «Create Key»), scrivi un nome a '
                  'piacere, per esempio "KBA", lascia vuoto il limite di '
                  'credito e conferma con «Create».',
                ),
              ),
              _point(
                3,
                const Text(
                  'Copia subito la chiave che appare (inizia con "sk-or-"): '
                  'OpenRouter la mostra una sola volta. Se la perdi, creane '
                  'un\'altra.',
                ),
              ),
              _point(
                4,
                Column(
                  children: [
                    Row(
                      children: [
                        Expanded(
                          child: TextField(
                            controller: _key,
                            obscureText: true,
                            decoration: const InputDecoration(
                              labelText: 'Chiave OpenRouter',
                            ),
                            onSubmitted: (_) => _save(),
                          ),
                        ),
                        const SizedBox(width: 8),
                        OutlinedButton.icon(
                          onPressed: _paste,
                          icon: const Icon(Icons.content_paste),
                          label: const Text('Incolla'),
                        ),
                      ],
                    ),
                    if (_error != null)
                      Padding(
                        padding: const EdgeInsets.only(top: 8),
                        child: Text(
                          _error!,
                          style: TextStyle(color: theme.colorScheme.error),
                        ),
                      ),
                  ],
                ),
              ),
              Card(
                color: theme.colorScheme.secondaryContainer,
                child: const Padding(
                  padding: EdgeInsets.all(12),
                  child: Text(
                    'Limiti dei modelli gratuiti: 50 richieste al giorno. '
                    'Acquistando una volta almeno 10 crediti (circa 10 \$) '
                    'diventano 1000 al giorno; i crediti non vengono consumati '
                    'dai modelli gratuiti.',
                  ),
                ),
              ),
              Card(
                color: theme.colorScheme.tertiaryContainer,
                child: Padding(
                  padding: const EdgeInsets.all(12),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text(
                        'Riservatezza: i modelli gratuiti sono offerti da '
                        'fornitori diversi, alcuni dei quali possono '
                        'conservare o usare le domande e gli estratti dei '
                        'documenti. Le preferenze si gestiscono nelle '
                        'impostazioni privacy di OpenRouter.',
                      ),
                      TextButton(
                        onPressed: () =>
                            launchUrl(Uri.parse(openRouterPrivacyUrl)),
                        child: const Text('Impostazioni privacy di OpenRouter'),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: const Text('Annulla'),
        ),
        FilledButton.icon(
          onPressed: _checking ? null : _save,
          icon: _checking
              ? const SizedBox(
                  width: 16,
                  height: 16,
                  child: CircularProgressIndicator(strokeWidth: 2),
                )
              : const Icon(Icons.verified_outlined),
          label: const Text('Verifica e salva'),
        ),
      ],
    );
  }
}
