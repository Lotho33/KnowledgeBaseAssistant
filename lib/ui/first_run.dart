import 'package:material_ui/material_ui.dart';

/// Primo avvio guidato: 1) knowledge base dal file .kba, 2) OpenRouter,
/// 3) prima domanda. Ogni passo si può saltare; lo stato viene riletto dopo
/// ogni azione con [hasKnowledgeBase] e [hasService].
class FirstRunWizard extends StatefulWidget {
  const FirstRunWizard({
    super.key,
    required this.hasKnowledgeBase,
    required this.hasService,
    required this.importKba,
    required this.connectOpenRouter,
    required this.useGemini,
  });

  final bool Function() hasKnowledgeBase;
  final bool Function() hasService;
  final Future<bool> Function() importKba;
  final Future<bool> Function() connectOpenRouter;
  final Future<bool> Function() useGemini;

  @override
  State<FirstRunWizard> createState() => _FirstRunWizardState();
}

/// Esito: la domanda di prova da fare (null = nessuna).
class FirstRunResult {
  const FirstRunResult(this.question);
  final String? question;
}

/// Domanda di prova proposta alla fine (modificabile).
const exampleQuestion = 'Di cosa parlano i documenti?';

class _FirstRunWizardState extends State<FirstRunWizard> {
  late int _step = widget.hasKnowledgeBase()
      ? (widget.hasService() ? 2 : 1)
      : 0;
  final _question = TextEditingController(text: exampleQuestion);
  bool _busy = false;

  Future<void> _run(Future<bool> Function() action, int next) async {
    setState(() => _busy = true);
    try {
      if (await action() && mounted) setState(() => _step = next);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Widget _done(String text) => Row(
    children: [
      Icon(Icons.check_circle_rounded, color: Colors.green.shade500, size: 20),
      const SizedBox(width: 8),
      Expanded(child: Text(text)),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final hasKb = widget.hasKnowledgeBase();
    final hasService = widget.hasService();
    return AlertDialog(
      title: const Text('Benvenuto! Prepariamo l\'assistente'),
      content: SizedBox(
        width: 620,
        child: SingleChildScrollView(
          child: Stepper(
            physics: const NeverScrollableScrollPhysics(),
            currentStep: _step,
            onStepTapped: _busy ? null : (i) => setState(() => _step = i),
            controlsBuilder: (_, _) => const SizedBox.shrink(),
            steps: [
              Step(
                title: const Text('Carica la knowledge base'),
                subtitle: const Text('Il file .kba che hai ricevuto'),
                isActive: _step >= 0,
                state: hasKb ? StepState.complete : StepState.indexed,
                content: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (hasKb)
                      _done('Knowledge base pronta.')
                    else
                      const Text(
                        'Contiene i documenti già elaborati e le '
                        'impostazioni consigliate.',
                      ),
                    const SizedBox(height: 10),
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [
                        FilledButton.icon(
                          onPressed: _busy
                              ? null
                              : () => _run(widget.importKba, 1),
                          icon: const Icon(Icons.file_open_outlined, size: 18),
                          label: Text(
                            hasKb
                                ? 'Importa un altro file'
                                : 'Scegli il file .kba',
                          ),
                        ),
                        TextButton(
                          onPressed: () => setState(() => _step = 1),
                          child: Text(
                            hasKb
                                ? 'Avanti'
                                : 'Non ce l\'ho, aggiungerò i documenti',
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
              Step(
                title: const Text('Collega OpenRouter'),
                subtitle: const Text('Il servizio che scrive le risposte'),
                isActive: _step >= 1,
                state: hasService ? StepState.complete : StepState.indexed,
                content: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (hasService)
                      _done('Servizio collegato.')
                    else
                      const Text(
                        'Una guida passo passo: account, ricarica di 10 € '
                        'una tantum, chiave. Pochi minuti.',
                      ),
                    const SizedBox(height: 10),
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [
                        if (hasService)
                          FilledButton(
                            onPressed: () => setState(() => _step = 2),
                            child: const Text('Avanti'),
                          )
                        else ...[
                          FilledButton.icon(
                            onPressed: _busy
                                ? null
                                : () => _run(widget.connectOpenRouter, 2),
                            icon: const Icon(Icons.link_rounded, size: 18),
                            label: const Text('Apri la guida'),
                          ),
                          TextButton(
                            onPressed: _busy
                                ? null
                                : () => _run(widget.useGemini, 2),
                            child: const Text('Ho una chiave Gemini'),
                          ),
                        ],
                      ],
                    ),
                  ],
                ),
              ),
              Step(
                title: const Text('Fai una domanda di prova'),
                isActive: _step >= 2,
                content: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (!hasService)
                      const Text(
                        'Prima collega un servizio (passo 2): senza, '
                        'l\'assistente non può rispondere.',
                      )
                    else ...[
                      const Text(
                        'Scrivi come parleresti a un collega, anche con '
                        'parole gergali. La prima risposta può richiedere '
                        'fino a un minuto.',
                      ),
                      const SizedBox(height: 10),
                      TextField(
                        controller: _question,
                        decoration: const InputDecoration(
                          border: OutlineInputBorder(),
                          labelText: 'Domanda',
                        ),
                      ),
                      const SizedBox(height: 10),
                      FilledButton.icon(
                        onPressed: () => Navigator.pop(
                          context,
                          FirstRunResult(
                            _question.text.trim().isEmpty
                                ? null
                                : _question.text.trim(),
                          ),
                        ),
                        icon: const Icon(Icons.send_rounded, size: 18),
                        label: const Text('Chiedi'),
                      ),
                    ],
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, const FirstRunResult(null)),
          child: const Text('Più tardi'),
        ),
      ],
    );
  }
}
