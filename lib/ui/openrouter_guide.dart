import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../src/rust/api/settings.dart' as settings_api;
import 'widgets.dart';

const openRouterHomeUrl = 'https://openrouter.ai/';
const openRouterCreditsUrl = 'https://openrouter.ai/settings/credits';
const openRouterPrivacyUrl = 'https://openrouter.ai/settings/privacy';
const openRouterKeysUrl = 'https://openrouter.ai/settings/keys';

/// Richieste gratuite al giorno dopo la ricarica una tantum.
const _fullDailyLimit = 1000;

/// Guida passo passo per collegare OpenRouter. Restituisce true se la chiave
/// è stata verificata e salvata.
Future<bool> showOpenRouterGuide(BuildContext context) async {
  final state = context.read<AppState>();
  final r = await showDialog<bool>(
    context: context,
    builder: (_) => OpenRouterGuide(
      saveKey: (key) async {
        final s = await settings_api.setOpenrouterKey(key: key);
        await state.refreshSettings();
        return s;
      },
      openUrl: (url) => launchUrl(Uri.parse(url)),
    ),
  );
  return r ?? false;
}

class OpenRouterGuide extends StatefulWidget {
  const OpenRouterGuide({
    super.key,
    required this.saveKey,
    required this.openUrl,
  });

  /// Verifica e salva la chiave; restituisce le richieste del giorno.
  final Future<settings_api.OpenRouterStatus> Function(String key) saveKey;
  final Future<void> Function(String url) openUrl;

  @override
  State<OpenRouterGuide> createState() => _OpenRouterGuideState();
}

class _OpenRouterGuideState extends State<OpenRouterGuide> {
  final _key = TextEditingController();
  bool _checking = false;
  String? _error;

  /// Chiave salvata ma ricarica non (ancora) risultante: limite basso.
  settings_api.OpenRouterStatus? _lowLimit;

  Future<void> _paste() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    setState(() => _key.text = data?.text?.trim() ?? '');
  }

  Future<void> _save() async {
    final key = _key.text.trim();
    if (key.isEmpty || key.contains(' ')) {
      setState(
        () => _error =
            'Incolla la chiave intera (un unico codice che inizia con '
            '"sk-or-").',
      );
      return;
    }
    setState(() {
      _checking = true;
      _error = null;
      _lowLimit = null;
    });
    try {
      final s = await widget.saveKey(key);
      if (!mounted) return;
      if (s.limit.toInt() < _fullDailyLimit) {
        // La chiave funziona, ma senza ricarica i limiti sono bassi.
        setState(() => _lowLimit = s);
        return;
      }
      Navigator.pop(context, true);
      ScaffoldMessenger.maybeOf(context)?.showSnackBar(
        SnackBar(
          content: Text(
            'OpenRouter collegato: ${s.remaining} richieste disponibili oggi.',
          ),
        ),
      );
    } catch (e) {
      if (mounted) setState(() => _error = errorText(e));
    } finally {
      if (mounted) setState(() => _checking = false);
    }
  }

  Widget _step(
    int n,
    String title,
    String text, {
    String? button,
    String? url,
    Widget? child,
  }) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 16),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          CircleAvatar(
            radius: 13,
            child: Text('$n', style: const TextStyle(fontSize: 12)),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(title, style: theme.textTheme.titleSmall),
                const SizedBox(height: 4),
                Text(text),
                if (button != null && url != null) ...[
                  const SizedBox(height: 8),
                  FilledButton.tonalIcon(
                    onPressed: () => widget.openUrl(url),
                    icon: const Icon(Icons.open_in_new, size: 16),
                    label: Text(button),
                  ),
                ],
                ?child,
              ],
            ),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final low = _lowLimit;
    return AlertDialog(
      title: const Text('Collega OpenRouter'),
      content: SizedBox(
        width: 680,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'OpenRouter dà accesso a modelli di intelligenza artificiale '
                'gratuiti, che l\'assistente usa per rispondere. Servono '
                'pochi minuti e una ricarica di 10 € da fare una volta sola.',
              ),
              const SizedBox(height: 16),
              _step(
                1,
                'Crea l\'account',
                'Apri OpenRouter e premi «Sign up» (va bene anche l\'account '
                    'Google). Se l\'hai già, accedi con «Sign in».',
                button: 'Apri OpenRouter',
                url: openRouterHomeUrl,
              ),
              _step(
                2,
                'Ricarica 10 € (una volta sola)',
                'Nella pagina dei crediti premi «Add Credits» e acquista '
                    'almeno 10 crediti (circa 10 €). I modelli gratuiti non '
                    'li consumano: la ricarica serve solo a passare da 50 a '
                    '1000 domande al giorno, per sempre.',
                button: 'Apri la pagina dei crediti',
                url: openRouterCreditsUrl,
              ),
              _step(
                3,
                'Permetti i modelli gratuiti',
                'Nelle impostazioni privacy attiva le opzioni per i modelli '
                    'gratuiti («free endpoints» / «free models»): senza, '
                    'OpenRouter li rifiuta. Nota: i fornitori dei modelli '
                    'gratuiti possono conservare domande ed estratti dei '
                    'documenti.',
                button: 'Apri le impostazioni privacy',
                url: openRouterPrivacyUrl,
              ),
              _step(
                4,
                'Crea la chiave e incollala qui',
                'Premi «Create API Key», scrivi un nome (es. "KBA"), lascia '
                    'vuoto il limite di credito e premi «Create». Copia '
                    'subito la chiave (inizia con "sk-or-"): viene mostrata '
                    'una sola volta.',
                button: 'Apri la pagina delle chiavi',
                url: openRouterKeysUrl,
                child: Padding(
                  padding: const EdgeInsets.only(top: 10),
                  child: FieldWithActions(
                    minWideWidth: 420,
                    field: TextField(
                      controller: _key,
                      obscureText: true,
                      decoration: const InputDecoration(
                        labelText: 'Chiave OpenRouter',
                        border: OutlineInputBorder(),
                      ),
                      onSubmitted: (_) => _save(),
                    ),
                    actions: [
                      OutlinedButton.icon(
                        onPressed: _paste,
                        icon: const Icon(Icons.content_paste, size: 18),
                        label: const Text('Incolla'),
                      ),
                    ],
                  ),
                ),
              ),
              if (_error != null)
                Text(_error!, style: TextStyle(color: theme.colorScheme.error)),
              if (low != null)
                Card(
                  color: theme.colorScheme.tertiaryContainer,
                  child: Padding(
                    padding: const EdgeInsets.all(12),
                    child: Text(
                      'La chiave funziona, ma OpenRouter concede solo '
                      '${low.limit} richieste al giorno: la ricarica del passo '
                      '2 non risulta ancora. Fai la ricarica e premi di nuovo '
                      '«Verifica e salva» (può servire qualche minuto), oppure '
                      'chiudi e continua con il limite basso.',
                      style: TextStyle(
                        color: theme.colorScheme.onTertiaryContainer,
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, low != null),
          child: Text(low != null ? 'Chiudi' : 'Annulla'),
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
