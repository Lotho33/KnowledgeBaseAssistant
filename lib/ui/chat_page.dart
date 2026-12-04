import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

import '../app_state.dart';
import '../src/rust/api/chat.dart' as chat_api;
import '../theme.dart';
import 'citations.dart';
import 'cited_figures.dart';
import 'document_viewer.dart';
import 'widgets.dart';

class ChatPage extends StatefulWidget {
  const ChatPage({super.key});

  @override
  State<ChatPage> createState() => _ChatPageState();
}

/// Messaggio della chat. Notifica i cambiamenti, così durante lo streaming
/// si ridisegna solo la risposta in corso e non tutta la pagina.
class _Msg extends ChangeNotifier {
  _Msg(
    this.role,
    this.content, {
    this.meta = '',
    this.id = 0,
    this.fromMemory = false,
    this.feedback = 0,
  });
  final String role;
  String content;
  String meta;
  int id;
  bool fromMemory;

  /// 1 = 👍, -1 = 👎, 0 = nessun giudizio.
  int feedback;

  void changed() => notifyListeners();
}

class _ChatPageState extends State<ChatPage> {
  List<chat_api.ChatInfo> _chats = [];
  int? _chatId;
  final List<_Msg> _messages = [];
  final _input = TextEditingController();
  final _scroll = ScrollController();
  final _inputFocus = FocusNode();
  StreamSubscription<chat_api.AnswerEvent>? _sub;
  final _status = ValueNotifier<String?>(null);
  bool _scrollScheduled = false;

  String get _ws => context.read<AppState>().workspaceId!;

  late final AppState _state = context.read<AppState>();

  @override
  void initState() {
    super.initState();
    _state.addListener(_askPending);
    _loadChats();
  }

  /// Domanda arrivata dal primo avvio guidato: nuova conversazione.
  void _askPending() {
    if (!mounted || _busy) return;
    final q = _state.takePendingQuestion();
    if (q == null) return;
    setState(() {
      _chatId = null;
      _messages.clear();
    });
    _send(q);
  }

  @override
  void dispose() {
    _state.removeListener(_askPending);
    _sub?.cancel();
    _status.dispose();
    super.dispose();
  }

  Future<void> _loadChats() async {
    final chats = await chat_api.listChats(workspace: _ws);
    if (!mounted) return;
    setState(() => _chats = chats);
    if (_chatId == null && chats.isNotEmpty) await _open(chats.first.id);
    _askPending();
  }

  Future<void> _open(int id) async {
    final msgs = await chat_api.chatMessages(workspace: _ws, chatId: id);
    setState(() {
      _chatId = id;
      _messages
        ..clear()
        ..addAll(
          msgs.map(
            (m) => _Msg(
              m.role,
              m.content,
              meta: m.meta,
              id: m.id,
              fromMemory: m.fromMemory,
              feedback: m.feedback,
            ),
          ),
        );
    });
    _scrollToEnd();
  }

  Future<void> _newChat() async {
    if (_busy) return;
    setState(() {
      _chatId = null;
      _messages.clear();
    });
    _inputFocus.requestFocus();
  }

  bool get _busy => _sub != null;

  Future<void> _send([String? text]) async {
    final q = (text ?? _input.text).trim();
    if (q.isEmpty || _busy) return;
    final ws = _ws;
    var chatId = _chatId;
    chatId ??= await chat_api.createChat(workspace: ws);
    _input.clear();
    final answer = _Msg('assistant', '');
    setState(() {
      _chatId = chatId;
      _messages
        ..add(_Msg('user', q))
        ..add(answer);
    });
    _status.value = 'Invio…';
    _scrollToEnd(force: true);

    _listen(
      ws,
      chat_api.ask(workspace: ws, chatId: chatId, question: q),
      answer,
    );
  }

  /// Chiede di nuovo la risposta al modello, ignorando la memoria.
  Future<void> _regenerate(_Msg m) async {
    if (_busy || _chatId == null || m.id == 0) return;
    final ws = _ws;
    final i = _messages.indexOf(m);
    final answer = _Msg('assistant', '');
    setState(() {
      // Restano la domanda e i messaggi precedenti; la risposta è sostituita.
      _messages.removeRange(i, _messages.length);
      _messages.add(answer);
    });
    _status.value = 'Invio…';
    _scrollToEnd(force: true);
    _listen(
      ws,
      chat_api.regenerate(workspace: ws, chatId: _chatId!, messageId: m.id),
      answer,
    );
  }

  Future<void> _feedback(_Msg m, int value) async {
    if (m.id == 0) return;
    final v = m.feedback == value ? 0 : value;
    await chat_api.setFeedback(workspace: _ws, messageId: m.id, value: v);
    m
      ..feedback = v
      ..changed();
    if (!mounted) return;
    if (v == 1) {
      showMessage(
        context,
        'Risposta approvata: verrà riusata per domande uguali o simili.',
      );
    } else if (v == -1) {
      showMessage(
        context,
        'Risposta tolta dalla memoria: la prossima volta verrà chiesta di nuovo al modello.',
      );
    }
  }

  void _listen(String ws, Stream<chat_api.AnswerEvent> stream, _Msg answer) {
    setState(() {}); // _busy cambia: aggiorna pulsanti e campo di testo.
    _sub = stream.listen(
      (e) {
        switch (e.kind) {
          case 'status':
            _status.value = e.text;
          case 'delta':
            _status.value = null;
            answer.content += e.text;
          case 'done':
            answer.meta = e.text;
            answer.id = e.messageId;
            answer.fromMemory = e.fromMemory;
          case 'error':
            answer.content +=
                '${answer.content.isEmpty ? '' : '\n\n'}⚠️ ${e.text}';
            answer.meta = 'errore';
        }
        answer.changed();
        _scrollToEnd();
      },
      onDone: () async {
        _status.value = null;
        setState(() => _sub = null);
        final chats = await chat_api.listChats(workspace: ws);
        if (mounted) setState(() => _chats = chats);
      },
      onError: (Object e) {
        answer
          ..content = '⚠️ ${errorText(e)}'
          ..changed();
        _status.value = null;
        setState(() => _sub = null);
      },
    );
  }

  /// Scorre in fondo al massimo una volta per fotogramma, e durante lo
  /// streaming solo se l'utente non è risalito a leggere.
  void _scrollToEnd({bool force = false}) {
    if (_scrollScheduled) return;
    _scrollScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scrollScheduled = false;
      if (!_scroll.hasClients) return;
      final p = _scroll.position;
      if (force || p.maxScrollExtent - p.pixels < 160) {
        _scroll.jumpTo(p.maxScrollExtent);
      }
    });
  }

  Future<void> _deleteChat(chat_api.ChatInfo c) async {
    final ok = await confirm(
      context,
      title: 'Eliminare la conversazione?',
      message: c.title,
      action: 'Elimina',
    );
    if (!ok) return;
    await chat_api.deleteChat(workspace: _ws, chatId: c.id);
    if (_chatId == c.id) {
      _chatId = null;
      _messages.clear();
    }
    await _loadChats();
  }

  @override
  Widget build(BuildContext context) {
    final state = context.watch<AppState>();
    final c = Theme.of(context).colorScheme;
    return Row(
      children: [
        Container(
          width: 270,
          decoration: BoxDecoration(
            color: c.surfaceContainerLow,
            border: Border(right: BorderSide(color: c.outlineVariant)),
          ),
          child: _chatList(),
        ),
        Expanded(
          child: Column(
            children: [
              Expanded(
                child: _messages.isEmpty
                    ? _welcome(state)
                    : ListView.builder(
                        controller: _scroll,
                        padding: const EdgeInsets.fromLTRB(28, 20, 28, 12),
                        itemCount: _messages.length,
                        itemBuilder: (_, i) {
                          final m = _messages[i];
                          return Center(
                            child: ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 920),
                              child: ListenableBuilder(
                                listenable: m,
                                builder: (_, _) => _bubble(m),
                              ),
                            ),
                          );
                        },
                      ),
              ),
              ValueListenableBuilder<String?>(
                valueListenable: _status,
                builder: (context, status, _) => status == null
                    ? const SizedBox.shrink()
                    : Padding(
                        padding: const EdgeInsets.fromLTRB(28, 0, 28, 4),
                        child: Row(
                          children: [
                            SizedBox(
                              width: 14,
                              height: 14,
                              child: CircularProgressIndicator(
                                strokeWidth: 2,
                                color: c.primary,
                              ),
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Text(
                                status,
                                style: Theme.of(context).textTheme.bodySmall
                                    ?.copyWith(color: c.onSurfaceVariant),
                              ),
                            ),
                          ],
                        ),
                      ),
              ),
              _composer(state),
            ],
          ),
        ),
      ],
    );
  }

  Widget _chatList() {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 14, 12, 8),
          child: FilledButton.icon(
            onPressed: _busy ? null : _newChat,
            icon: const Icon(Icons.add_rounded),
            label: const Text('Nuova conversazione'),
          ),
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(20, 10, 20, 6),
          child: Text(
            'CONVERSAZIONI',
            style: theme.textTheme.labelSmall?.copyWith(
              color: c.onSurfaceVariant,
              letterSpacing: 0.8,
            ),
          ),
        ),
        Expanded(
          child: ListView(
            padding: const EdgeInsets.symmetric(horizontal: 8),
            children: [
              for (final ch in _chats)
                Padding(
                  padding: const EdgeInsets.only(bottom: 2),
                  child: ListTile(
                    dense: true,
                    selected: ch.id == _chatId,
                    contentPadding: const EdgeInsets.only(left: 12, right: 4),
                    title: Text(
                      ch.title,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodyMedium?.copyWith(
                        fontWeight: ch.id == _chatId ? FontWeight.w600 : null,
                      ),
                    ),
                    subtitle: Text(
                      ch.createdAt,
                      style: theme.textTheme.labelSmall?.copyWith(
                        color: c.onSurfaceVariant,
                      ),
                    ),
                    onTap: _busy ? null : () => _open(ch.id),
                    trailing: IconButton(
                      tooltip: 'Elimina',
                      icon: const Icon(Icons.delete_outline_rounded, size: 18),
                      onPressed: _busy ? null : () => _deleteChat(ch),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _welcome(AppState state) {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    final ready = state.hasProvider && state.documents.isNotEmpty;
    const examples = [
      (Icons.summarize_outlined, 'Di cosa parlano i documenti caricati?'),
      (
        Icons.alt_route_rounded,
        'Quali documenti riguardano la gestione dei resi e cosa dicono?',
      ),
      (
        Icons.format_list_numbered_rounded,
        'Come si esegue la procedura di …? Elencami i passi.',
      ),
      (Icons.event_outlined, 'Quali scadenze devo rispettare per …?'),
    ];
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 680),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 64,
                height: 64,
                decoration: BoxDecoration(
                  color: c.primaryContainer,
                  borderRadius: BorderRadius.circular(20),
                ),
                child: Icon(
                  Icons.forum_rounded,
                  size: 32,
                  color: c.onPrimaryContainer,
                ),
              ),
              const SizedBox(height: 18),
              Text(
                'Chiedi qualcosa su «${state.workspace?.name ?? ''}»',
                style: theme.textTheme.headlineSmall,
                textAlign: TextAlign.center,
              ),
              const SizedBox(height: 8),
              Text(
                ready
                    ? 'Le risposte citano le fonti: clicca su un riferimento '
                          'come D3 p.12 per aprire il documento alla pagina giusta.'
                    : !state.hasProvider
                    ? 'Prima configura la chiave API nelle Impostazioni.'
                    : 'Prima aggiungi dei documenti nella sezione Documenti.',
                textAlign: TextAlign.center,
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: c.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 28),
              if (ready)
                GridView.count(
                  crossAxisCount: 2,
                  shrinkWrap: true,
                  physics: const NeverScrollableScrollPhysics(),
                  mainAxisSpacing: 10,
                  crossAxisSpacing: 10,
                  childAspectRatio: 3.6,
                  children: [
                    for (final (icon, e) in examples)
                      Card(
                        clipBehavior: Clip.antiAlias,
                        child: InkWell(
                          onTap: () {
                            if (e.contains('…')) {
                              _input.text = e;
                              _inputFocus.requestFocus();
                            } else {
                              _send(e);
                            }
                          },
                          child: Padding(
                            padding: const EdgeInsets.symmetric(horizontal: 14),
                            child: Row(
                              children: [
                                Icon(icon, size: 20, color: c.primary),
                                const SizedBox(width: 12),
                                Expanded(
                                  child: Text(
                                    e,
                                    maxLines: 2,
                                    overflow: TextOverflow.ellipsis,
                                    style: theme.textTheme.bodyMedium,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _bubble(_Msg m) {
    final theme = Theme.of(context);
    final c = theme.colorScheme;
    final isUser = m.role == 'user';
    if (isUser) {
      return Align(
        alignment: Alignment.centerRight,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 640),
          child: Container(
            margin: const EdgeInsets.only(top: 14, bottom: 6, left: 80),
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 11),
            decoration: BoxDecoration(
              color: c.primary,
              borderRadius: const BorderRadius.only(
                topLeft: Radius.circular(18),
                topRight: Radius.circular(18),
                bottomLeft: Radius.circular(18),
                bottomRight: Radius.circular(6),
              ),
            ),
            child: SelectableText(
              m.content,
              style: theme.textTheme.bodyLarge?.copyWith(color: c.onPrimary),
            ),
          ),
        ),
      );
    }
    final error = m.meta == 'errore';
    final md = markdownStyle(theme);
    return Padding(
      padding: const EdgeInsets.only(top: 8, bottom: 10),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Container(
            width: 32,
            height: 32,
            margin: const EdgeInsets.only(right: 12, top: 2),
            decoration: BoxDecoration(
              color: error ? c.errorContainer : c.primaryContainer,
              borderRadius: BorderRadius.circular(10),
            ),
            child: Icon(
              error ? Icons.error_outline_rounded : Icons.auto_awesome_rounded,
              size: 17,
              color: error ? c.onErrorContainer : c.onPrimaryContainer,
            ),
          ),
          Expanded(
            child: Container(
              padding: const EdgeInsets.fromLTRB(18, 14, 18, 8),
              decoration: BoxDecoration(
                color: c.surfaceContainerLow,
                borderRadius: BorderRadius.circular(kRadiusL),
                border: Border.all(color: c.outlineVariant),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (m.content.isEmpty)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 8),
                      child: Text(
                        'Sto pensando…',
                        style: theme.textTheme.bodyMedium?.copyWith(
                          color: c.onSurfaceVariant,
                          fontStyle: FontStyle.italic,
                        ),
                      ),
                    )
                  else
                    MarkdownBody(
                      data: linkCitations(m.content),
                      selectable: true,
                      styleSheet: md,
                      onTapLink: (text, href, title) {
                        final ct = parseCitationLink(href);
                        if (ct != null) {
                          openDocument(
                            context,
                            ct.documentId,
                            page: ct.page,
                            section: ct.section,
                          );
                        }
                      },
                    ),
                  // Figure delle pagine citate, a risposta completa.
                  if (m.meta.isNotEmpty && !error && m.content.isNotEmpty)
                    CitedFigures(
                      workspace: context.read<AppState>().workspaceId!,
                      answer: m.content,
                    ),
                  if (m.meta.isNotEmpty) ...[
                    const SizedBox(height: 10),
                    Divider(color: c.outlineVariant),
                    const SizedBox(height: 4),
                    Row(
                      children: [
                        if (m.fromMemory) ...[
                          Container(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 8,
                              vertical: 3,
                            ),
                            decoration: BoxDecoration(
                              color: c.tertiaryContainer,
                              borderRadius: BorderRadius.circular(999),
                            ),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Icon(
                                  Icons.history_rounded,
                                  size: 14,
                                  color: c.onTertiaryContainer,
                                ),
                                const SizedBox(width: 4),
                                Text(
                                  'Dalla memoria',
                                  style: theme.textTheme.labelSmall?.copyWith(
                                    color: c.onTertiaryContainer,
                                    fontWeight: FontWeight.w600,
                                  ),
                                ),
                              ],
                            ),
                          ),
                          const SizedBox(width: 8),
                        ],
                        Expanded(
                          child: Text(
                            m.meta,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: theme.textTheme.labelSmall?.copyWith(
                              color: c.onSurfaceVariant,
                            ),
                          ),
                        ),
                        if (m.id != 0) ...[
                          _action(
                            'Risposta corretta (salvala in memoria)',
                            m.feedback == 1
                                ? Icons.thumb_up_rounded
                                : Icons.thumb_up_outlined,
                            () => _feedback(m, 1),
                            active: m.feedback == 1,
                          ),
                          _action(
                            'Risposta sbagliata (non riusarla)',
                            m.feedback == -1
                                ? Icons.thumb_down_rounded
                                : Icons.thumb_down_outlined,
                            () => _feedback(m, -1),
                            active: m.feedback == -1,
                          ),
                          _action(
                            'Rigenera (chiedi di nuovo al modello)',
                            Icons.refresh_rounded,
                            () => _regenerate(m),
                          ),
                        ],
                        _action('Copia risposta', Icons.copy_rounded, () {
                          Clipboard.setData(ClipboardData(text: m.content));
                          showMessage(context, 'Risposta copiata');
                        }),
                      ],
                    ),
                  ],
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _action(
    String tooltip,
    IconData icon,
    VoidCallback onPressed, {
    bool active = false,
  }) {
    final c = Theme.of(context).colorScheme;
    return IconButton(
      tooltip: tooltip,
      visualDensity: VisualDensity.compact,
      icon: Icon(
        icon,
        size: 17,
        color: active ? c.primary : c.onSurfaceVariant,
      ),
      onPressed: _busy ? null : onPressed,
    );
  }

  Widget _composer(AppState state) {
    final enabled = state.hasProvider && !_busy;
    final c = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.fromLTRB(28, 6, 28, 18),
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 920),
          child: Container(
            padding: const EdgeInsets.fromLTRB(16, 6, 8, 6),
            decoration: BoxDecoration(
              color: c.surfaceContainerLow,
              borderRadius: BorderRadius.circular(22),
              border: Border.all(color: c.outlineVariant),
              boxShadow: [
                BoxShadow(
                  color: Colors.black.withValues(alpha: 0.06),
                  blurRadius: 16,
                  offset: const Offset(0, 4),
                ),
              ],
            ),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                Expanded(
                  child: CallbackShortcuts(
                    bindings: {
                      const SingleActivator(LogicalKeyboardKey.enter): _send,
                    },
                    child: TextField(
                      controller: _input,
                      focusNode: _inputFocus,
                      enabled: enabled,
                      minLines: 1,
                      maxLines: 6,
                      decoration: const InputDecoration(
                        hintText:
                            'Scrivi una domanda…  (Invio per inviare, '
                            'Maiusc+Invio per andare a capo)',
                        filled: false,
                        border: InputBorder.none,
                        enabledBorder: InputBorder.none,
                        focusedBorder: InputBorder.none,
                        disabledBorder: InputBorder.none,
                        contentPadding: EdgeInsets.symmetric(vertical: 12),
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                IconButton.filled(
                  tooltip: 'Invia',
                  onPressed: enabled ? _send : null,
                  style: IconButton.styleFrom(
                    minimumSize: const Size(42, 42),
                    shape: const CircleBorder(),
                  ),
                  icon: _busy
                      ? SizedBox(
                          width: 18,
                          height: 18,
                          child: CircularProgressIndicator(
                            strokeWidth: 2,
                            color: c.onSurfaceVariant,
                          ),
                        )
                      : const Icon(Icons.arrow_upward_rounded),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
