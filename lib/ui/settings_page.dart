import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';

import '../app_state.dart';
import '../src/rust/api/chat.dart' as chat_api;
import '../src/rust/api/compile.dart' as compile_api;
import '../src/rust/api/settings.dart' as settings_api;
import '../src/rust/api/update.dart' as update_api;
import 'api_key_wizard.dart';
import 'openrouter_guide.dart';
import 'update_dialog.dart';
import 'widgets.dart';

class SettingsPage extends StatefulWidget {
  const SettingsPage({super.key});

  @override
  State<SettingsPage> createState() => _SettingsPageState();
}

class _SettingsPageState extends State<SettingsPage> {
  final _key = TextEditingController();
  final _instructions = TextEditingController();
  final _budget = TextEditingController();
  List<settings_api.ModelChoice> _choices = [];
  String? _effectiveModel;
  settings_api.OpenRouterStatus? _orStatus;
  List<String> _chain = [];
  chat_api.MemoryStats? _memory;
  bool _busy = false;
  bool _loadedInstructions = false;
  bool _loadingModels = false;

  @override
  void initState() {
    super.initState();
    _init();
  }

  Future<void> _init() async {
    final state = context.read<AppState>();
    final s = state.settings;
    _budget.text = '${s?.contextBudget ?? 250000}';
    _instructions.text = await settings_api.getWorkspaceInstructions(
      workspace: state.workspaceId!,
    );
    if (mounted) setState(() => _loadedInstructions = true);
    await _loadMemory();
    await _reload();
  }

  Future<void> _loadMemory() async {
    final ws = context.read<AppState>().workspaceId;
    if (ws == null) return;
    final m = await chat_api.answerMemoryStats(workspace: ws);
    if (mounted) setState(() => _memory = m);
  }

  /// Ricarica stato, modelli e catena (dopo ogni cambio di chiave o scelta).
  Future<void> _reload() async {
    if (mounted) setState(() => _loadingModels = true);
    settings_api.OpenRouterStatus? st;
    var choices = <settings_api.ModelChoice>[];
    var chain = <String>[];
    String? eff;
    try {
      st = await settings_api.openrouterStatus();
    } catch (_) {}
    try {
      choices = await settings_api.answerModelOptions();
      chain = await settings_api.fallbackChain();
      eff = await settings_api.effectiveModel();
    } catch (_) {
      // Nessun servizio collegato o rete assente: lo stato lo segnala.
    }
    if (mounted) {
      setState(() {
        _orStatus = st;
        _choices = choices;
        _chain = chain;
        _effectiveModel = eff;
        _loadingModels = false;
      });
    }
  }

  Future<void> _saveKey() async {
    final state = context.read<AppState>();
    setState(() => _busy = true);
    try {
      await settings_api.setApiKey(key: _key.text);
      _key.clear();
      await state.refreshSettings();
      await _reload();
      if (mounted) showMessage(context, 'Chiave verificata e salvata');
    } catch (e) {
      if (mounted) showMessage(context, errorText(e), error: true);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _connectOpenRouter() async {
    if (await showOpenRouterGuide(context)) await _reload();
  }

  Future<void> _useGemini() async {
    final state = context.read<AppState>();
    if (await showApiKeyWizard(context)) {
      await settings_api.setGeminiEnabled(enabled: true);
      await state.refreshSettings();
      await _reload();
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final s = state.settings;
    final theme = Theme.of(context);
    final narrow = MediaQuery.sizeOf(context).width < 700;
    final geminiOn = (s?.hasApiKey ?? false) && (s?.geminiEnabled ?? true);
    final hasService = geminiOn || (s?.hasOpenrouterKey ?? false);

    final left = <Widget>[
      _section(context, 'Stato', icon: Icons.health_and_safety_outlined, [
        SetupStatus(
          hasService: hasService,
          loading: _loadingModels,
          model: _effectiveModel,
          openRouter: _orStatus,
          onConnectOpenRouter: _connectOpenRouter,
          onUseGemini: _useGemini,
        ),
      ]),
      if (hasService)
        _section(
          context,
          'Modello per le risposte',
          icon: Icons.auto_awesome_outlined,
          [
            const Text(
              'Lascia «Automatico»: se un modello è occupato o ha finito le '
              'richieste del giorno, l\'assistente passa da solo al successivo.',
            ),
            const SizedBox(height: 12),
            LayoutBuilder(
              builder: (context, box) => DropdownMenu<String?>(
                width: box.maxWidth,
                initialSelection: s?.model,
                requestFocusOnTap: false,
                label: const Text('Modello'),
                leadingIcon: const Icon(Icons.auto_awesome_outlined, size: 20),
                menuHeight: 380,
                dropdownMenuEntries: [
                  DropdownMenuEntry(
                    value: null,
                    label:
                        'Automatico (consigliato)'
                        '${_effectiveModel != null && s?.model == null ? ' — $_effectiveModel' : ''}',
                    leadingIcon: const Icon(Icons.bolt_rounded, size: 18),
                  ),
                  for (final m in _choices)
                    DropdownMenuEntry(
                      value: m.id,
                      label: m.label,
                      leadingIcon: const Icon(Icons.memory_rounded, size: 18),
                      trailingIcon: Text(
                        m.provider,
                        style: Theme.of(context).textTheme.labelSmall,
                      ),
                    ),
                ],
                onSelected: (v) async {
                  await settings_api.setModel(model: v);
                  await state.refreshSettings();
                  await _reload();
                },
              ),
            ),
            if (_chain.isNotEmpty) ...[
              const SizedBox(height: 12),
              Text(
                'Ordine in cui vengono provati:',
                style: theme.textTheme.labelLarge,
              ),
              for (final (i, m) in _chain.indexed)
                Text('${i + 1}. $m', style: theme.textTheme.bodySmall),
            ],
          ],
        ),
      _section(context, 'OpenRouter', icon: Icons.alt_route_rounded, [
        Text(
          s?.hasOpenrouterKey ?? false
              ? (_orStatus == null
                    ? 'Collegato.'
                    : 'Collegato · domande gratuite oggi: ${_orStatus!.used} '
                          'usate su ${_orStatus!.limit} (ne restano '
                          '${_orStatus!.remaining}).')
              : 'Modelli di intelligenza artificiale gratuiti, con una '
                    'ricarica di 10 € da fare una volta sola.',
        ),
        const SizedBox(height: 8),
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: [
            FilledButton.tonalIcon(
              onPressed: _connectOpenRouter,
              icon: const Icon(Icons.school_outlined, size: 18),
              label: Text(
                s?.hasOpenrouterKey ?? false
                    ? 'Sostituisci la chiave (guida)'
                    : 'Collega OpenRouter (guida)',
              ),
            ),
            if (s?.hasOpenrouterKey ?? false)
              TextButton(
                onPressed: () async {
                  final ok = await confirm(
                    context,
                    title: 'Scollegare OpenRouter?',
                    message:
                        'La chiave viene tolta da questo computer. Senza un '
                        'altro servizio collegato l\'assistente non può '
                        'rispondere.',
                    action: 'Scollega',
                  );
                  if (!ok) return;
                  await settings_api.deleteOpenrouterKey();
                  await state.refreshSettings();
                  await _reload();
                },
                child: const Text('Scollega'),
              ),
          ],
        ),
      ]),
    ];

    final right = <Widget>[
      _section(context, 'Aspetto', icon: Icons.palette_outlined, [
        AdaptiveChoice<ThemeMode>(
          minWideWidth: 420,
          options: const [
            (ThemeMode.dark, 'Scuro', Icons.dark_mode_outlined),
            (ThemeMode.light, 'Chiaro', Icons.light_mode_outlined),
            (
              ThemeMode.system,
              'Come il sistema',
              Icons.brightness_auto_outlined,
            ),
          ],
          selected: state.themeMode,
          onChanged: state.setThemeMode,
        ),
      ]),
      _section(
        context,
        'Versione e aggiornamenti',
        icon: Icons.system_update_alt_rounded,
        [
          Text('Versione installata: ${update_api.appVersion()}'),
          const SizedBox(height: 4),
          Text(
            'All\'avvio l\'app controlla se c\'è una versione nuova e la '
            'segnala in alto. L\'aggiornamento non tocca documenti, '
            'conversazioni e impostazioni.',
            style: theme.textTheme.bodySmall,
          ),
          const SizedBox(height: 8),
          Align(
            alignment: Alignment.centerLeft,
            child: OutlinedButton.icon(
              onPressed: () async {
                try {
                  final u = await state.checkForUpdate();
                  if (!context.mounted) return;
                  if (u == null) {
                    showMessage(context, 'Hai già l\'ultima versione');
                  } else {
                    await showUpdateDialog(context, u);
                  }
                } catch (e) {
                  if (context.mounted) {
                    showMessage(context, errorText(e), error: true);
                  }
                }
              },
              icon: const Icon(Icons.refresh_rounded, size: 18),
              label: const Text('Controlla aggiornamenti'),
            ),
          ),
        ],
      ),
      _section(
        context,
        'Google Gemini (facoltativo)',
        icon: Icons.diamond_outlined,
        [
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const Text('Usa Gemini come riserva'),
            subtitle: Text(
              s?.geminiEnabled ?? true
                  ? 'Riserva: si usa solo se OpenRouter non risponde (o se '
                        'scegli un modello Gemini).'
                  : 'Spento: si usa solo OpenRouter.',
            ),
            value: s?.geminiEnabled ?? true,
            onChanged: (v) async {
              await settings_api.setGeminiEnabled(enabled: v);
              await state.refreshSettings();
              await _reload();
            },
          ),
          Text(
            s?.hasApiKey ?? false
                ? 'Chiave Gemini configurata.'
                : 'Serve una chiave di Google AI Studio.',
          ),
          const SizedBox(height: 8),
          FieldWithActions(
            field: TextField(
              controller: _key,
              obscureText: true,
              decoration: InputDecoration(
                labelText: s?.hasApiKey ?? false
                    ? 'Sostituisci chiave Gemini'
                    : 'Chiave Gemini',
                border: const OutlineInputBorder(),
              ),
              onSubmitted: (_) => _saveKey(),
            ),
            actions: [
              FilledButton(
                onPressed: _busy ? null : _saveKey,
                child: _busy
                    ? const SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      )
                    : const Text('Verifica e salva'),
              ),
              if (s?.hasApiKey ?? false)
                TextButton(
                  onPressed: () async {
                    await settings_api.deleteApiKey();
                    await state.refreshSettings();
                    await _reload();
                  },
                  child: const Text('Rimuovi'),
                ),
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              TextButton.icon(
                onPressed: _useGemini,
                icon: const Icon(Icons.school_outlined, size: 18),
                label: const Text('Guida per ottenere la chiave'),
              ),
              TextButton.icon(
                onPressed: () => launchUrl(Uri.parse(aiStudioKeysUrl)),
                icon: const Icon(Icons.open_in_new, size: 16),
                label: const Text('Apri Google AI Studio'),
              ),
            ],
          ),
          const SizedBox(height: 8),
          Card(
            color: theme.colorScheme.tertiaryContainer,
            child: Padding(
              padding: const EdgeInsets.all(12),
              child: Text(
                'Riservatezza: con il piano GRATUITO di Gemini, Google può '
                'usare i contenuti inviati (domande ed estratti dei documenti) '
                'per migliorare i propri prodotti, anche con revisione umana. '
                'Con il piano a pagamento no.',
                style: TextStyle(color: theme.colorScheme.onTertiaryContainer),
              ),
            ),
          ),
        ],
      ),
      _advanced(context, state, s),
    ];

    return SettingsLayout(
      padding: EdgeInsets.all(narrow ? 12 : 24),
      title: Text('Impostazioni', style: theme.textTheme.headlineSmall),
      left: left,
      right: right,
    );
  }

  /// Impostazioni per chi configura l'app: chiuse di default.
  Widget _advanced(
    BuildContext context,
    AppState state,
    settings_api.AppSettings? s,
  ) {
    final theme = Theme.of(context);
    Widget sub(String title, List<Widget> children) => Padding(
      padding: const EdgeInsets.only(top: 12, bottom: 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(title, style: theme.textTheme.titleSmall),
          const SizedBox(height: 6),
          ...children,
        ],
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: 16),
      child: Card(
        clipBehavior: Clip.antiAlias,
        child: ExpansionTile(
          leading: const Icon(Icons.tune_rounded),
          title: const Text('Impostazioni avanzate'),
          subtitle: const Text(
            'Per chi configura l\'app: di solito non serve toccarle.',
          ),
          childrenPadding: const EdgeInsets.fromLTRB(22, 0, 22, 16),
          expandedCrossAxisAlignment: CrossAxisAlignment.start,
          children: [
            sub('Compilazione della knowledge base', [
              const Text(
                'I documenti vengono rielaborati in background: le pagine dei '
                'PDF vengono lette come immagini, il risultato viene '
                'controllato contro il testo originale e ogni documento '
                'riceve una scheda. Servizio da usare:',
              ),
              const SizedBox(height: 8),
              AdaptiveChoice<String>(
                minWideWidth: 640,
                options: const [
                  ('openrouter', 'OpenRouter, poi Gemini', null),
                  ('gemini', 'Gemini, poi OpenRouter', null),
                  ('openrouter_only', 'Solo OpenRouter', null),
                ],
                selected: s?.compileProvider ?? 'openrouter',
                onChanged: (v) async {
                  await settings_api.setCompileProvider(provider: v);
                  await state.refreshSettings();
                },
              ),
              const SizedBox(height: 8),
              OutlinedButton.icon(
                onPressed: () async {
                  final ok = await confirm(
                    context,
                    title: 'Ricompilare tutti i documenti?',
                    message:
                        'Tutti i documenti verranno rielaborati da capo. '
                        'Consuma richieste del servizio e può richiedere ore.',
                    action: 'Ricompila',
                  );
                  if (!ok) return;
                  await compile_api.recompileAll(workspace: state.workspaceId!);
                  await state.refreshDocuments();
                },
                icon: const Icon(Icons.restart_alt_rounded, size: 18),
                label: const Text('Ricompila tutto'),
              ),
            ]),
            sub('Memoria delle risposte', [
              const Text(
                'Le domande uguali o molto simili a una già fatta riusano la '
                'risposta salvata, senza chiamare il modello. Le risposte '
                'salvate non valgono più se cambiano i documenti.',
              ),
              if (_memory != null) ...[
                const SizedBox(height: 6),
                Text(
                  '${_memory!.answers} risposte salvate '
                  '(${_memory!.approved} approvate con 👍) · '
                  '${_memory!.reuses} richieste risparmiate.',
                ),
              ],
              const SizedBox(height: 8),
              OutlinedButton.icon(
                onPressed: (_memory?.answers ?? 0) == 0
                    ? null
                    : () async {
                        final ok = await confirm(
                          context,
                          title: 'Svuotare la memoria delle risposte?',
                          message:
                              'Le prossime domande verranno chieste di nuovo '
                              'al modello.',
                          action: 'Svuota',
                        );
                        if (!ok) return;
                        await chat_api.clearAnswerMemory(
                          workspace: state.workspaceId!,
                        );
                        await _loadMemory();
                      },
                icon: const Icon(Icons.delete_sweep_outlined, size: 18),
                label: const Text('Svuota memoria'),
              ),
            ]),
            sub('Contesto', [
              const Text(
                'Quanti token di documenti inviare al massimo a ogni domanda '
                'con Gemini; sopra il limite si inviano solo gli estratti più '
                'pertinenti. Con OpenRouter il limite è sempre ~35.000 token.',
              ),
              const SizedBox(height: 8),
              FieldWithActions(
                fieldWidth: 200,
                minWideWidth: 340,
                field: TextField(
                  controller: _budget,
                  keyboardType: TextInputType.number,
                  decoration: const InputDecoration(labelText: 'Token massimi'),
                ),
                actions: [
                  OutlinedButton(
                    onPressed: () async {
                      final v = int.tryParse(_budget.text.replaceAll('.', ''));
                      if (v == null) return;
                      await settings_api.setContextBudget(tokens: v);
                      await state.refreshSettings();
                      await state.refreshDocuments();
                      if (context.mounted) showMessage(context, 'Salvato');
                    },
                    child: const Text('Salva'),
                  ),
                ],
              ),
            ]),
            sub('Istruzioni per «${state.workspace?.name ?? ''}»', [
              const Text(
                'Aggiunte alle istruzioni di base: chi usa l\'assistente, '
                'terminologia, cosa privilegiare.',
              ),
              const SizedBox(height: 8),
              TextField(
                controller: _instructions,
                enabled: _loadedInstructions,
                minLines: 4,
                maxLines: 12,
                decoration: const InputDecoration(border: OutlineInputBorder()),
              ),
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  OutlinedButton(
                    onPressed: () async {
                      await settings_api.setWorkspaceInstructions(
                        workspace: state.workspaceId!,
                        instructions: _instructions.text,
                      );
                      if (context.mounted) showMessage(context, 'Salvato');
                    },
                    child: const Text('Salva istruzioni'),
                  ),
                  TextButton(
                    onPressed: () => showDialog<void>(
                      context: context,
                      builder: (ctx) => AlertDialog(
                        title: const Text('Istruzioni di base'),
                        content: SizedBox(
                          width: 640,
                          height: MediaQuery.sizeOf(ctx).height * 0.7,
                          child: SingleChildScrollView(
                            child: SelectableText(
                              settings_api.defaultInstructions(),
                            ),
                          ),
                        ),
                        actions: [
                          TextButton(
                            onPressed: () => Navigator.pop(ctx),
                            child: const Text('Chiudi'),
                          ),
                        ],
                      ),
                    ),
                    child: const Text('Mostra istruzioni di base'),
                  ),
                ],
              ),
            ]),
            sub('Dati', [SelectableText('Cartella dati: ${state.dataDir}')]),
          ],
        ),
      ),
    );
  }

  Widget _section(
    BuildContext context,
    String title,
    List<Widget> children, {
    IconData? icon,
  }) {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 16),
      child: SizedBox(
        width: double.infinity,
        child: Card(
          child: Padding(
            padding: MediaQuery.sizeOf(context).width < 700
                ? const EdgeInsets.fromLTRB(14, 14, 14, 16)
                : const EdgeInsets.fromLTRB(22, 18, 22, 22),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Container(
                      width: 32,
                      height: 32,
                      decoration: BoxDecoration(
                        color: c.primaryContainer,
                        borderRadius: BorderRadius.circular(9),
                      ),
                      child: Icon(
                        icon ?? Icons.settings_outlined,
                        size: 18,
                        color: c.onPrimaryContainer,
                      ),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Text(title, style: theme.textTheme.titleMedium),
                    ),
                  ],
                ),
                const SizedBox(height: 14),
                DefaultTextStyle.merge(
                  style: theme.textTheme.bodyMedium?.copyWith(
                    color: c.onSurface,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: children,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Riassunto in linguaggio semplice: l'assistente può rispondere? Con cosa?
/// Se manca qualcosa, il pulsante per sistemarlo.
class SetupStatus extends StatelessWidget {
  const SetupStatus({
    super.key,
    required this.hasService,
    required this.loading,
    required this.model,
    required this.openRouter,
    required this.onConnectOpenRouter,
    required this.onUseGemini,
  });

  final bool hasService;
  final bool loading;

  /// Primo modello che risponderà (nome comprensibile).
  final String? model;
  final settings_api.OpenRouterStatus? openRouter;
  final VoidCallback onConnectOpenRouter;
  final VoidCallback onUseGemini;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    Widget line(IconData icon, Color color, String text) => Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Icon(icon, color: color, size: 22),
        const SizedBox(width: 10),
        Expanded(child: Text(text, style: theme.textTheme.bodyLarge)),
      ],
    );
    if (!hasService) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          line(
            Icons.warning_amber_rounded,
            c.error,
            'Non ancora pronto: l\'assistente deve essere collegato a un '
            'servizio di intelligenza artificiale per rispondere.',
          ),
          const SizedBox(height: 12),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              FilledButton.icon(
                onPressed: onConnectOpenRouter,
                icon: const Icon(Icons.link_rounded, size: 18),
                label: const Text('Collega OpenRouter (consigliato)'),
              ),
              TextButton(
                onPressed: onUseGemini,
                child: const Text('Usa una chiave Gemini'),
              ),
            ],
          ),
        ],
      );
    }
    final or = openRouter;
    final low = or != null && or.limit.toInt() < 1000;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        line(
          Icons.check_circle_rounded,
          Colors.green.shade500,
          loading && model == null
              ? 'Pronto. Controllo i modelli disponibili…'
              : model == null
              ? 'Pronto.'
              : 'Pronto. Le risposte usano $model.',
        ),
        if (or != null) ...[
          const SizedBox(height: 8),
          line(
            Icons.today_rounded,
            c.primary,
            'Domande gratuite rimaste oggi: ${or.remaining} su ${or.limit}.',
          ),
        ],
        if (low) ...[
          const SizedBox(height: 8),
          line(
            Icons.info_outline_rounded,
            c.tertiary,
            'La ricarica di OpenRouter non risulta: con 10 € una tantum le '
            'domande gratuite diventano 1000 al giorno.',
          ),
          const SizedBox(height: 4),
          TextButton(
            onPressed: onConnectOpenRouter,
            child: const Text('Apri la guida'),
          ),
        ],
      ],
    );
  }
}

class SettingsLayout extends StatelessWidget {
  const SettingsLayout({
    super.key,
    required this.title,
    required this.left,
    required this.right,
    this.padding = const EdgeInsets.all(24),
    this.twoColumnsWidth = 1300,
  });

  final Widget title;
  final List<Widget> left;
  final List<Widget> right;
  final EdgeInsets padding;
  final double twoColumnsWidth;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, box) {
        if (box.maxWidth >= twoColumnsWidth) {
          return SingleChildScrollView(
            padding: padding,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                title,
                const SizedBox(height: 24),
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(child: Column(children: left)),
                    const SizedBox(width: 16),
                    Expanded(child: Column(children: right)),
                  ],
                ),
              ],
            ),
          );
        }
        return ListView(
          padding: padding,
          children: [
            Center(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 1100),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    title,
                    const SizedBox(height: 24),
                    ...left,
                    ...right,
                  ],
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}
