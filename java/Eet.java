import javax.imageio.ImageIO;
import javax.swing.*;
import javax.swing.border.EmptyBorder;
import javax.swing.event.DocumentEvent;
import javax.swing.event.DocumentListener;
import javax.swing.filechooser.FileNameExtensionFilter;
import javax.swing.table.DefaultTableModel;
import javax.swing.table.TableRowSorter;
import javax.swing.text.BadLocationException;
import java.awt.*;
import java.awt.datatransfer.DataFlavor;
import java.awt.event.KeyAdapter;
import java.awt.event.KeyEvent;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.awt.event.WindowAdapter;
import java.awt.event.WindowEvent;
import java.awt.image.BufferedImage;
import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Properties;
import java.util.concurrent.ThreadLocalRandom;
import java.util.concurrent.TimeUnit;
import java.util.regex.Pattern;
import java.util.stream.Stream;

/**
 * Enuma Elish Tests (EET): servidor e cliente juntos, mundo do Enki com
 * shaders da Ishtar e árvores, numa interface só.
 *
 * Swing puro (sem dependências), Java 17+, copiando o padrão do launcher
 * do Enki de verdade: toolbar com Jogar 3D, configurações à esquerda com
 * seções, abas Mapa, Mundos, Natureza e Avançado à direita, console
 * embaixo com fonte ajustável, barra de status com progresso, processo
 * assíncrono com Parar, config persistida em eet.properties, validações
 * antes de rodar e arrastar .bin para dentro da janela.
 *
 * O 3D junta as peças: mundo e scatter do Enki, cor, água e céu da
 * Ishtar dentro do render dela, árvores dela como modelo. O botão
 * Jogar chama `eet jogar3d --world-file ... --seed ... --hora ...`
 * e o movimento espelha o dela, WASD move,
 * Shift corre, Espaço pula ou sobe, Ctrl desce ou agacha, F alterna
 * andar e voar, roda do mouse muda a velocidade, clique captura o
 * mouse, Esc libera ou sai. Com cidade do Marduk a camera inicial
 * nasce perto da capital, T cicla assentamentos e 1..9 vao direto.
 *
 *   javac -d out Eet.java
 *   java -cp out Eet [binario-eet] [mundo.bin] [--cache pasta]
 *       [--marduk cidade.obj|cidade.bin|manifesto.json|pasta]
 *   java -cp out Eet --headless [binario-eet] mundo.bin
 *   java -cp out Eet --listar-mundos pasta-do-cache
 */
public final class Eet extends JFrame {
    private static final String[] CAMADAS = {
        "composto", "tipo", "iluminacao", "sombra", "fluxo", "agua", "arvores", "ceu"
    };
    private static final String[] GENEROS = {"sem-nuvem", "cirrus", "cirrocumulus",
        "cirrostratus", "altocumulus", "altostratus", "nimbostratus", "stratocumulus",
        "stratus", "cumulus", "cumulonimbus", "tempo"};
    private static final String[] PRESETS_TEMPO = {"manual", "convectivo",
        "tempestade", "frente", "cirrus", "limpo"};
    private static final String[] PRESETS_ASTRO = {"desligada", "noite-limpa",
        "dois-sois", "lua-cheia", "galaxia", "por-do-sol-lua"};
    private static final Path CONFIG = Path.of("eet.properties");

    /**
     * Estado da barra de progresso, puro e testavel sem janela.
     *
     * A causa do piscar relatado em 2026-12-29: o timer da agua
     * pedia preview a cada 180 ms e cada pedido ligava a barra
     * indeterminada com texto "preview...", cada DONE desligava,
     * punha 100 e texto com ms, e o pedido pendente religava tudo
     * no mesmo instante. A barra alternava varias vezes por segundo
     * sem acompanhar fluxo nenhum.
     *
     * Aqui a tarefa tem identidade: pedido substituido na mesma
     * tarefa nao reinicia valor nem texto, fracao so anda para
     * frente, pintura sai em lote no maximo a cada 100 ms e a
     * conclusao espera um periodo de graca. Se outro pedido da
     * mesma tarefa chega na graca, a conclusao cancela e a barra
     * segue como estava. So depois do silencio ela completa e
     * limpa. Memoria e cache sao rotulo separado e nao entram
     * neste estado, entao nao redesenham a barra.
     */
    static final class FluxoProgresso {
        record Estado(boolean visivel, int valor, boolean indeterminado, String texto) {}

        private String tarefa;
        private String rotulo = "";
        private String rotuloFinal = "";
        private boolean indeterminado;
        private int valor;
        private long concluirEm = -1;
        private long limparEm = -1;
        private long ultimaPintura = -10_000;
        private boolean sujo;
        private Estado pintado = new Estado(false, 0, false, "");
        int pinturas;

        void iniciar(long agora, String novaTarefa, String novoRotulo, boolean indet) {
            if (novaTarefa.equals(tarefa)) {
                // mesma tarefa, pedido substituido ou novo quadro do
                // preview continuo: cancela conclusao pendente e nao
                // reinicia valor, modo nem texto a toa
                concluirEm = -1;
                limparEm = -1;
                rotuloFinal = "";
                if (!novoRotulo.equals(rotulo)) { rotulo = novoRotulo; sujo = true; }
                return;
            }
            tarefa = novaTarefa;
            rotulo = novoRotulo;
            indeterminado = indet;
            valor = 0;
            concluirEm = -1;
            limparEm = -1;
            sujo = true;
        }

        void atualizar(long agora, String tarefaAlvo, double fracao, String novoRotulo) {
            if (!tarefaAlvo.equals(tarefa)) iniciar(agora, tarefaAlvo, novoRotulo, false);
            concluirEm = -1;
            limparEm = -1;
            int pct = (int) Math.round(Math.max(0.0, Math.min(1.0, fracao)) * 100);
            if (pct > valor) { valor = pct; sujo = true; }
            if (indeterminado) { indeterminado = false; sujo = true; }
            if (!novoRotulo.equals(rotulo)) { rotulo = novoRotulo; sujo = true; }
        }

        void concluir(long agora, String tarefaAlvo, String rotuloFinal, long gracaMs) {
            if (!tarefaAlvo.equals(tarefa)) return;
            // rotulo final so entra na transicao: durante a graca
            // o texto pintado nao alterna a cada quadro
            this.rotuloFinal = rotuloFinal;
            concluirEm = agora + gracaMs;
            limparEm = concluirEm + 800;
            sujo = true;
        }

        void falhar(long agora, String tarefaAlvo, String rotuloFinal) {
            if (!tarefaAlvo.equals(tarefa)) return;
            rotulo = rotuloFinal;
            indeterminado = false;
            concluirEm = agora;
            limparEm = agora + 1200;
            sujo = true;
        }

        void cancelar() {
            tarefa = null;
            rotulo = "";
            indeterminado = false;
            valor = 0;
            concluirEm = -1;
            limparEm = -1;
            sujo = true;
        }

        /** Estado para pintar agora, ou null se nada mudou ou se a
         *  taxa de pintura ainda nao liberou. Transicao final fura
         *  a taxa para a barra nao ficar atrasada no fim. */
        Estado tick(long agora) {
            boolean transicao = false;
            if (concluirEm >= 0 && agora >= concluirEm && valor < 100) {
                valor = 100;
                indeterminado = false;
                if (!rotuloFinal.isEmpty()) rotulo = rotuloFinal;
                transicao = true;
                sujo = true;
            }
            if (limparEm >= 0 && agora >= limparEm && tarefa != null) {
                tarefa = null;
                rotulo = "";
                valor = 0;
                indeterminado = false;
                concluirEm = -1;
                limparEm = -1;
                transicao = true;
                sujo = true;
            }
            if (!sujo) return null;
            if (!transicao && agora - ultimaPintura < 100) return null;
            Estado novo = tarefa == null
                ? new Estado(false, 0, false, "")
                : new Estado(true, valor, indeterminado,
                    indeterminado ? rotulo : valor + "% " + rotulo);
            sujo = false;
            if (novo.equals(pintado)) return null;
            pintado = novo;
            ultimaPintura = agora;
            pinturas++;
            return novo;
        }
    }

    // ---- configurações persistidas, como o Settings do Enki ----
    private final Properties cfg = new Properties();
    private int logFont = 12;

    // ---- painel da esquerda ----
    private final JTextField binary = new JTextField(30);
    private final JTextField worldFile = new JTextField(30);
    private final JTextField cacheDir = new JTextField("cache", 30);
    // Cidade do Marduk sobre o mundo no Jogar 3D: pasta do
    // gerador, pasta saida, cidade.obj, cidade-lod1.obj,
    // cidade.bin ou manifesto.json. Vazio desliga.
    private final JTextField marduk = new JTextField(30);
    // Fluxo de um clique, pedido de Mateus em 2026-12-29:
    // gerar cidades para o mundo selecionado e abrir o 3D,
    // sem cacar pasta, arquivo nem comando na mao.
    private final JComboBox<String> mardukEstilo = new JComboBox<>(
        new String[] {"mesopotamico", "vila", "deserto", "costeiro"});
    private final JButton gerarCidades = new JButton("Gerar cidades e jogar");
    private final JLabel worldInfo = new JLabel(" ");
    private final JSpinner seed = spin(7L, 0L, 4_294_967_295L, 1L, "0");
    private final JButton rndSeed = new JButton("Aleatória");
    private final JSlider hora = new JSlider(0, 240, 105);
    private final JLabel horaValor = new JLabel("10.5h");
    private final JComboBox<String> camada = new JComboBox<>(CAMADAS);
    private final JComboBox<String> genero = new JComboBox<>(GENEROS);
    // Nucleos por fracao, pedido de Mateus em 2026-12-29 para
    // ver o minimo do minimo. Editavel: fracao, percentual ou
    // numero absoluto tambem valem.
    private final JComboBox<String> nucleos = new JComboBox<>(
        new String[] {"1/8", "1/4", "1/2", "3/4", "todos", "1", "2", "4"});
    // CPU-only: do EeePC 701 ao ThinkPad P, SPARC pela reserva C99.
    private final JComboBox<String> perfilCpu = new JComboBox<>(
        new String[] {"auto", "eeepc701", "sparc-v8", "ultrasparc", "equilibrado", "thinkpad-p"});
    private final JCheckBox aoVivo = new JCheckBox("Atualizar ao vivo", true);
    private final JSpinner mesh = spin(1024, 64, 8192, 64, "0");
    private final JSpinner view = spin(0.0, 0.0, 400_000.0, 500.0, "0");
    private final JSpinner speed = spin(8.0, 0.5, 400.0, 0.5, "0.0");
    private final JSpinner width = spin(1600, 640, 7680, 80, "0");
    private final JSpinner height = spin(900, 360, 4320, 60, "0");
    private final JCheckBox walk = new JCheckBox("Começar andando no chão (F alterna voar/andar)", false);
    private final JCheckBox animacaoAgua = new JCheckBox("Água se movendo", true);
    private final JSpinner velocidadeTempo = spin(1.0, 0.1, 8.0, 0.1, "0.0");
    private final JCheckBox goticulas = new JCheckBox("Gotículas nas quedas", true);
    private final JSpinner ventoDir = spin(35.0, 0.0, 360.0, 5.0, "0");
    private final JSpinner ventoForca = spin(6.0, 0.0, 30.0, 0.5, "0.0");
    private final JSpinner alturaOnda = spin(0.35, 0.0, 3.0, 0.05, "0.00");
    private final JComboBox<String> presetTempo = new JComboBox<>(PRESETS_TEMPO);
    private final JSpinner tempAr = spin(30.0, -20.0, 45.0, 0.5, "0.0");
    private final JSpinner urBaixa = spin(0.65, 0.0, 1.0, 0.01, "0.00");
    private final JSpinner urMedia = spin(0.55, 0.0, 1.0, 0.01, "0.00");
    private final JSpinner urAlta = spin(0.75, 0.0, 1.0, 0.01, "0.00");
    private final JSpinner cape = spin(600.0, 0.0, 5000.0, 50.0, "0");
    private final JSpinner dtSim = spin(0.0, 0.0, 86400.0, 60.0, "0");
    private final JComboBox<String> presetAstro = new JComboBox<>(PRESETS_ASTRO);
    // tempo e fase somam ao preset: dias avancam orbita e fase da
    // lua, radianos giram o planeta sem trocar de cena
    private final JSpinner astroDt = spin(0.0, -3650.0, 3650.0, 0.25, "0.00");
    private final JSpinner astroDfase = spin(0.0, -12.57, 12.57, 0.05, "0.00");
    // Editor de ceu completo, pedido de Mateus em 2026-12-29.
    private final JSpinner nSois = spin(2, 1, 4, 1, "0");
    private final JSpinner nLuas = spin(1, 0, 4, 1, "0");
    private final JSpinner ganhoGalaxia = spin(0.04, 0.0, 1.0, 0.01, "0.00");
    private final JSpinner ganhoNebulosa = spin(0.35, 0.0, 4.0, 0.05, "0.00");
    private final JSpinner ganhoEstrelas = spin(1.0, 0.0, 4.0, 0.05, "0.00");
    private final JSpinner ganhoLuar = spin(1.0, 0.0, 8.0, 0.1, "0.0");
    private final JSpinner exposicao = spin(1.0, 0.05, 20.0, 0.05, "0.00");
    private final JSpinner corForte = spin(1.0, 0.0, 1.0, 0.05, "0.00");
    // Relogio do simulador: velocidade, pausa e passo.
    private final JSpinner relogioVelocidade = spin(60.0, 1.0, 86400.0, 10.0, "0");
    private final JCheckBox relogioPausado = new JCheckBox("Relógio do simulador pausado", false);
    private final JSpinner passoTempo = spin(0.0, 0.0, 86400.0, 60.0, "0");
    private double tempoAgua = 0.0;
    private volatile boolean rodando;
    // Tick do preview: agua animada nas camadas de agua e relogio
    // do simulador em qualquer camada. O servidor avanca o tempo
    // simulado pelo tempo real entre pedidos, em lote, entao o
    // tick so precisa pedir de novo; pedido durante outro vira
    // pendente e so o ultimo vale, sem travar a janela. Sem isso
    // a camada ceu nunca pedia de novo e a velocidade 86400 nao
    // mexia nuvem nem hora, bug de 2026-12-29.
    private final Timer aguaTimer = new Timer(180, e -> tickPreview());

    private void tickPreview() {
        if (rodando) return;
        String c = String.valueOf(camada.getSelectedItem());
        boolean agua = animacaoAgua.isSelected()
            && (c.equals("agua") || c.equals("composto") || c.equals("fluxo"));
        boolean relogio = previewProcess != null && previewProcess.isAlive()
            && !relogioPausado.isSelected()
            && num(relogioVelocidade).doubleValue() > 0;
        if (!agua && !relogio) return;
        if (agua) tempoAgua += 0.18 * num(velocidadeTempo).doubleValue();
        renderizar();
    }

    // ---- ações e saída ----
    private final JButton play = new JButton("Jogar 3D");
    private final JButton fotoCpu = new JButton("Foto CPU");
    private final JButton render = new JButton("Renderizar no servidor");
    private final JButton maps = new JButton("Gerar mapas 2D");
    private final JButton stop = new JButton("Parar");
    private final JTextArea log = new JTextArea(10, 80);
    private final JLabel status = new JLabel(" pronto");
    private final JLabel memoria = new JLabel(" memoria -");
    private final JProgressBar progressBar = new JProgressBar(0, 100);
    private final FluxoProgresso fluxoProgresso = new FluxoProgresso();
    private final Timer progressTimer = new Timer(100, e -> aplicarProgresso());
    private final java.util.concurrent.atomic.AtomicReference<String> progressLinhaPendente =
        new java.util.concurrent.atomic.AtomicReference<>();
    private final java.util.concurrent.atomic.AtomicBoolean progressAgendado =
        new java.util.concurrent.atomic.AtomicBoolean();
    private String layerSignature = "";
    private volatile Process processo;
    // servidor de preview persistente: mundo, scatter e superficie
    // carregam uma vez; pedido novo nao paga processo novo nem as
    // seis camadas. Pedido durante outro vira pendente e so o
    // ultimo vale, que e o cancelamento pratico do ao vivo.
    private Process previewProcess;
    private Writer previewIn;
    private String previewWorld = null;
    private volatile boolean previewBusy;
    private volatile String previewPending;
    private int previewSeq;
    private final java.util.Set<String> camadasValidas = new java.util.HashSet<>();
    private final Map<Path, String> worldInfoCache = new LinkedHashMap<>();
    private final java.util.Queue<String> logQueue = new java.util.concurrent.ConcurrentLinkedQueue<>();
    private final Timer logTimer = new Timer(100, e -> flushLog());
    private final Timer validateTimer = new Timer(350, e -> validateWorld());
    private final Timer refreshTimer = new Timer(400, e -> refreshWorlds());

    // ---- mapa ----
    private final ImageView mapView = new ImageView();
    private final JLabel mapSummary = new JLabel(" ");
    private final DefaultTableModel layerModel = new DefaultTableModel(
        new Object[] {"Camada", "Arquivo", "MB", "Data"}, 0) {
        @Override public boolean isCellEditable(int r, int c) { return false; }
    };
    private final JTable layerTable = new JTable(layerModel);
    private Path pastaRender;
    private JFrame mapWindow;
    private final ImageView mapWindowView = new ImageView();

    // ---- mundos ----
    private final DefaultListModel<Path> worlds = new DefaultListModel<>();
    private final JList<Path> worldList = new JList<>(worlds);
    private final JTextField worldFilter = new JTextField();
    private final JLabel worldSummary = new JLabel(" ");
    private List<Path> allWorlds = List.of();

    // ---- natureza ----
    private final JComboBox<String> plantSpecies = new JComboBox<>();
    private final JSlider plantAge = new JSlider(1, 130, 60);
    private final PlantView plantView = new PlantView();
    private final JLabel plantInfo = new JLabel(" ");
    private final Timer plantTimer = new Timer(40, e -> plantView.spin());
    private boolean speciesLoaded;

    // ---- avançado ----
    private final DefaultTableModel tuneModel = new DefaultTableModel(
        new Object[] {"Grupo", "Parâmetro", "Valor", "Padrão"}, 0) {
        @Override public boolean isCellEditable(int r, int c) { return c == 2; }
    };
    private final JTable tuneTable = new JTable(tuneModel);
    private final TableRowSorter<DefaultTableModel> tuneSorter = new TableRowSorter<>(tuneModel);
    private final JTextField tuneFilter = new JTextField();
    private final Map<String, String> tuning = new LinkedHashMap<>();
    private boolean tuneLoaded;

    private final Timer liveTimer = new Timer(600, e -> {
        if (aoVivo.isSelected() && !rodando) renderizar();
    });

    private Eet(Path binario, Path mundoBin, Path cache, Path cidadeMarduk) {
        super("Enuma Elish Tests (EET)");
        loadConfig();
        binary.setText(cfg.getProperty("binary", binario.toString()));
        worldFile.setText(mundoBin != null ? mundoBin.toAbsolutePath().toString()
            : cfg.getProperty("worldFile", ""));
        cacheDir.setText(cache != null ? cache.toString() : cfg.getProperty("cacheDir", "cache"));
        // Cidade vinda da linha de comando (--marduk ou --cidade,
        // o Abrir no EET do Marduk) preenche o campo e persiste
        // pelo collect() normal ao fechar, igual a escolha a mao.
        marduk.setText(cidadeMarduk != null ? cidadeMarduk.toString()
            : cfg.getProperty("marduk", ""));
        mardukEstilo.setSelectedItem(cfg.getProperty("mardukEstilo", "mesopotamico"));
        seed.setValue(longCfg("seed", 7L));
        hora.setValue((int) Math.round(doubleCfg("hora", 10.5) * 10));
        camada.setSelectedItem(cfg.getProperty("camada", "composto"));
        genero.setSelectedItem(cfg.getProperty("genero", "cumulus"));
        aoVivo.setSelected(Boolean.parseBoolean(cfg.getProperty("aoVivo", "true")));
        nucleos.setEditable(true);
        nucleos.setSelectedItem(cfg.getProperty("nucleos", "todos"));
        nucleos.setToolTipText("Fracao do processador: 1/8, 1/4, 1/2, todos ou numero. GPU fora do limite.");
        mesh.setValue((int) longCfg("mesh", 1024));
        view.setValue(doubleCfg("view", 0));
        speed.setValue(doubleCfg("speed", 8));
        width.setValue((int) longCfg("width", 1600));
        height.setValue((int) longCfg("height", 900));
        walk.setSelected(Boolean.parseBoolean(cfg.getProperty("walk", "false")));
        animacaoAgua.setSelected(Boolean.parseBoolean(cfg.getProperty("animacaoAgua", "true")));
        velocidadeTempo.setValue(doubleCfg("velocidadeTempo", 1.0));
        goticulas.setSelected(Boolean.parseBoolean(cfg.getProperty("goticulas", "true")));
        ventoDir.setValue(doubleCfg("ventoDir", 35.0));
        ventoForca.setValue(doubleCfg("ventoForca", 6.0));
        alturaOnda.setValue(doubleCfg("alturaOnda", 0.35));
        presetTempo.setSelectedItem(cfg.getProperty("presetTempo", "manual"));
        tempAr.setValue(doubleCfg("tempAr", 30.0));
        urBaixa.setValue(doubleCfg("urBaixa", 0.65));
        urMedia.setValue(doubleCfg("urMedia", 0.55));
        urAlta.setValue(doubleCfg("urAlta", 0.75));
        cape.setValue(doubleCfg("cape", 600.0));
        dtSim.setValue(doubleCfg("dtSim", 0.0));
        presetAstro.setSelectedItem(cfg.getProperty("presetAstro", "desligada"));
        astroDt.setValue(doubleCfg("astroDt", 0.0));
        astroDfase.setValue(doubleCfg("astroDfase", 0.0));
        nSois.setValue((int) longCfg("nSois", 2));
        nLuas.setValue((int) longCfg("nLuas", 1));
        ganhoGalaxia.setValue(doubleCfg("ganhoGalaxia", 0.04));
        ganhoNebulosa.setValue(doubleCfg("ganhoNebulosa", 0.35));
        ganhoEstrelas.setValue(doubleCfg("ganhoEstrelas", 1.0));
        ganhoLuar.setValue(doubleCfg("ganhoLuar", 1.0));
        exposicao.setValue(doubleCfg("exposicao", 1.0));
        corForte.setValue(doubleCfg("corForte", 1.0));
        relogioVelocidade.setValue(doubleCfg("relogioVelocidade", 60.0));
        relogioPausado.setSelected(Boolean.parseBoolean(cfg.getProperty("relogioPausado", "false")));
        passoTempo.setValue(doubleCfg("passoTempo", 0.0));
        logFont = (int) longCfg("logFont", 12);
        for (String k : cfg.stringPropertyNames()) {
            if (k.startsWith("tune.")) tuning.put(k.substring(5), cfg.getProperty(k));
        }

        setDefaultCloseOperation(EXIT_ON_CLOSE);
        addWindowListener(new WindowAdapter() {
            @Override public void windowClosing(WindowEvent e) {
                collect();
                cfg.setProperty("winW", String.valueOf(getWidth()));
                cfg.setProperty("winH", String.valueOf(getHeight()));
                saveConfig();
                stopProcess();
            }
        });
        log.setEditable(false);
        log.setFont(new Font(Font.MONOSPACED, Font.PLAIN, logFont));
        horaValor.setText((hora.getValue() / 10.0) + "h");
        liveTimer.setRepeats(false);
        aguaTimer.setRepeats(true);
        aguaTimer.start();
        logTimer.setRepeats(true);
        progressTimer.setRepeats(true);
        progressTimer.start();
        validateTimer.setRepeats(false);
        refreshTimer.setRepeats(false);

        JTabbedPane tabs = new JTabbedPane();
        tabs.addTab("Mapa", mapTab());
        tabs.addTab("Mundos", worldsTab());
        tabs.addTab("Natureza", natureTab());
        tabs.addTab("Avançado", advancedTab());
        tabs.addChangeListener(e -> {
            String t = tabs.getTitleAt(tabs.getSelectedIndex());
            if ("Avançado".equals(t)) loadTuning(false);
            if ("Natureza".equals(t)) { loadSpecies(); plantTimer.start(); }
            else plantTimer.stop();
        });

        JSplitPane lower = new JSplitPane(JSplitPane.VERTICAL_SPLIT, tabs, consolePanel());
        lower.setResizeWeight(0.62);
        lower.setDividerLocation(430);
        JSplitPane main = new JSplitPane(JSplitPane.HORIZONTAL_SPLIT, settingsScroll(), lower);
        main.setResizeWeight(0.30);
        main.setDividerLocation(470);

        setLayout(new BorderLayout());
        add(toolbar(), BorderLayout.NORTH);
        add(main, BorderLayout.CENTER);
        add(statusBar(), BorderLayout.SOUTH);
        dropFiles(getRootPane());
        wireLive();
        setRunning(false);
        refreshWorlds();
        validateWorld();
        Dimension scr = Toolkit.getDefaultToolkit().getScreenSize();
        int w = (int) longCfg("winW", 1280);
        int h = (int) longCfg("winH", 840);
        setSize(Math.max(900, Math.min(w, scr.width)), Math.max(600, Math.min(h, scr.height)));
        setLocationRelativeTo(null);
        append("EET pronto. Jogar 3D abre o mundo do Enki com Ishtar dentro e árvores do scatter dela.");
    }

    // ================================================================ config
    private void loadConfig() {
        try (InputStream in = Files.newInputStream(CONFIG)) {
            cfg.load(in);
        } catch (IOException ignored) {
            // primeira execução: padrões
        }
    }

    private void saveConfig() {
        try (OutputStream out = Files.newOutputStream(CONFIG)) {
            cfg.store(out, "Enuma Elish Tests");
        } catch (IOException ignored) {
            // sem permissão de escrita: segue em memória, como no Enki
        }
    }

    private long longCfg(String k, long d) {
        try { return Long.parseLong(cfg.getProperty(k)); } catch (RuntimeException e) { return d; }
    }

    private double doubleCfg(String k, double d) {
        try { return Double.parseDouble(cfg.getProperty(k)); } catch (RuntimeException e) { return d; }
    }

    /** UI para config, centralizado como o collect() do Enki. */
    private void collect() {
        collectTuning();
        cfg.setProperty("binary", binary.getText().trim());
        cfg.setProperty("worldFile", worldFile.getText().trim());
        cfg.setProperty("cacheDir", cacheDir.getText().trim().isEmpty() ? "cache" : cacheDir.getText().trim());
        cfg.setProperty("marduk", marduk.getText().trim());
        cfg.setProperty("mardukEstilo", String.valueOf(mardukEstilo.getSelectedItem()));
        cfg.setProperty("seed", String.valueOf(num(seed).longValue()));
        cfg.setProperty("hora", String.valueOf(hora.getValue() / 10.0));
        Object c = camada.getSelectedItem();
        cfg.setProperty("camada", c == null ? "composto" : c.toString());
        Object g = genero.getSelectedItem();
        cfg.setProperty("genero", g == null ? "cumulus" : g.toString());
        cfg.setProperty("aoVivo", String.valueOf(aoVivo.isSelected()));
        cfg.setProperty("nucleos", String.valueOf(nucleos.getSelectedItem()));
        cfg.setProperty("mesh", String.valueOf(num(mesh).intValue()));
        cfg.setProperty("view", String.valueOf(num(view).doubleValue()));
        cfg.setProperty("speed", String.valueOf(num(speed).doubleValue()));
        cfg.setProperty("width", String.valueOf(num(width).intValue()));
        cfg.setProperty("height", String.valueOf(num(height).intValue()));
        cfg.setProperty("walk", String.valueOf(walk.isSelected()));
        cfg.setProperty("animacaoAgua", String.valueOf(animacaoAgua.isSelected()));
        cfg.setProperty("velocidadeTempo", String.valueOf(num(velocidadeTempo).doubleValue()));
        cfg.setProperty("goticulas", String.valueOf(goticulas.isSelected()));
        cfg.setProperty("ventoDir", String.valueOf(num(ventoDir).doubleValue()));
        cfg.setProperty("ventoForca", String.valueOf(num(ventoForca).doubleValue()));
        cfg.setProperty("alturaOnda", String.valueOf(num(alturaOnda).doubleValue()));
        cfg.setProperty("presetTempo", String.valueOf(presetTempo.getSelectedItem()));
        cfg.setProperty("tempAr", String.valueOf(num(tempAr).doubleValue()));
        cfg.setProperty("urBaixa", String.valueOf(num(urBaixa).doubleValue()));
        cfg.setProperty("urMedia", String.valueOf(num(urMedia).doubleValue()));
        cfg.setProperty("urAlta", String.valueOf(num(urAlta).doubleValue()));
        cfg.setProperty("cape", String.valueOf(num(cape).doubleValue()));
        cfg.setProperty("dtSim", String.valueOf(num(dtSim).doubleValue()));
        cfg.setProperty("presetAstro", String.valueOf(presetAstro.getSelectedItem()));
        cfg.setProperty("astroDt", String.valueOf(num(astroDt).doubleValue()));
        cfg.setProperty("astroDfase", String.valueOf(num(astroDfase).doubleValue()));
        cfg.setProperty("nSois", String.valueOf(num(nSois).intValue()));
        cfg.setProperty("nLuas", String.valueOf(num(nLuas).intValue()));
        cfg.setProperty("ganhoGalaxia", String.valueOf(num(ganhoGalaxia).doubleValue()));
        cfg.setProperty("ganhoNebulosa", String.valueOf(num(ganhoNebulosa).doubleValue()));
        cfg.setProperty("ganhoEstrelas", String.valueOf(num(ganhoEstrelas).doubleValue()));
        cfg.setProperty("ganhoLuar", String.valueOf(num(ganhoLuar).doubleValue()));
        cfg.setProperty("exposicao", String.valueOf(num(exposicao).doubleValue()));
        cfg.setProperty("corForte", String.valueOf(num(corForte).doubleValue()));
        cfg.setProperty("relogioVelocidade", String.valueOf(num(relogioVelocidade).doubleValue()));
        cfg.setProperty("relogioPausado", String.valueOf(relogioPausado.isSelected()));
        cfg.setProperty("passoTempo", String.valueOf(num(passoTempo).doubleValue()));
        cfg.setProperty("logFont", String.valueOf(logFont));
        cfg.stringPropertyNames().stream().filter(k -> k.startsWith("tune.")).toList()
            .forEach(cfg::remove);
        tuning.forEach((k, v) -> cfg.setProperty("tune." + k, v));
    }

    // ================================================================ barras
    private JToolBar toolbar() {
        play.addActionListener(e -> jogar3d());
        play.setToolTipText("Abrir o mundo em 3D no app do Enki: WASD move, Shift corre, "
            + "Espaço pula/sobe, Ctrl desce, F alterna andar/voar, roda muda a velocidade, "
            + "clique captura o mouse, Esc libera/sai");
        render.addActionListener(e -> renderizar());
        render.setToolTipText("Servidor calcula as camadas com a Ishtar, cliente mostra pronto");
        maps.addActionListener(e -> startEngine(comandoEnki("map"), "mapas 2D"));
        maps.setToolTipText("Gerar os mapas 2D do Enki em out/");
        stop.addActionListener(e -> stopProcess());
        stop.setToolTipText("Encerrar o processo do motor");
        JButton save = new JButton("Salvar config");
        save.addActionListener(e -> {
            collect();
            saveConfig();
            append("configurações salvas em eet.properties");
        });
        JToolBar tb = new JToolBar();
        tb.setFloatable(false);
        tb.setBorder(new EmptyBorder(6, 8, 6, 8));
        tb.add(play);
        gerarCidades.addActionListener(e -> gerarCidadesEJogar());
        gerarCidades.setToolTipText("Um clique: gera assentamentos do Marduk para o mundo "
            + "selecionado e abre o Jogar 3D ja com as cidades, minimapa e bussola");
        tb.add(gerarCidades);
        fotoCpu.addActionListener(e -> fotoCpu());
        fotoCpu.setToolTipText("Render CPU-only sem GPU no perfil escolhido, do EeePC 701 ao ThinkPad P");
        tb.add(fotoCpu);
        tb.addSeparator(new Dimension(8, 0));
        tb.add(render);
        tb.add(maps);
        tb.addSeparator(new Dimension(8, 0));
        tb.add(stop);
        tb.add(Box.createHorizontalGlue());
        tb.add(save);
        return tb;
    }

    private JPanel statusBar() {
        progressBar.setStringPainted(true);
        progressBar.setPreferredSize(new Dimension(360, 20));
        progressBar.setString("");
        JPanel p = new JPanel(new BorderLayout(8, 0));
        p.setBorder(new EmptyBorder(2, 8, 2, 8));
        p.add(status, BorderLayout.WEST);
        JPanel direita = new JPanel(new BorderLayout(8, 0));
        direita.add(memoria, BorderLayout.WEST);
        direita.add(progressBar, BorderLayout.EAST);
        p.add(direita, BorderLayout.EAST);
        return p;
    }

    private static long agoraMs() { return System.currentTimeMillis(); }

    private void aplicarProgresso() {
        FluxoProgresso.Estado e = fluxoProgresso.tick(agoraMs());
        if (e == null) return;
        if (progressBar.isIndeterminate() != e.indeterminado()) {
            progressBar.setIndeterminate(e.indeterminado());
        }
        if (progressBar.getValue() != e.valor()) progressBar.setValue(e.valor());
        if (!e.texto().equals(progressBar.getString())) progressBar.setString(e.texto());
    }

    private void setStatus(String texto) {
        if (!texto.equals(status.getText())) status.setText(texto);
    }

    /** Linha de progresso vinda de thread leitora: guarda so a
     *  ultima e agenda uma unica ida a EDT. Rajada de linhas nao
     *  vira rajada de repaint nem de invokeLater. */
    private void filaProgresso(String tarefa, String line) {
        progressLinhaPendente.set(tarefa + "\n" + line);
        if (progressAgendado.compareAndSet(false, true)) {
            SwingUtilities.invokeLater(() -> {
                progressAgendado.set(false);
                String pendente = progressLinhaPendente.getAndSet(null);
                if (pendente == null) return;
                int corte = pendente.indexOf('\n');
                showProgress(pendente.substring(0, corte), pendente.substring(corte + 1));
            });
        }
    }

    /** linha "PROGRESS 0.42 etapa" do motor vira barra, como no Enki.
     *  Fracao monotonica por tarefa e pintura em lote pelo
     *  FluxoProgresso; memoria e cache vao para o rotulo proprio,
     *  sem redesenhar a barra, e saem do texto da etapa para o
     *  texto ficar estavel entre atualizacoes. */
    private void showProgress(String tarefa, String line) {
        String[] f = line.trim().split("\\s+", 3);
        try {
            double fracao = Double.parseDouble(f[1]);
            String stage = f.length > 2 ? f[2] : "";
            int m = stage.indexOf("memoria ");
            if (m >= 0) {
                String rotuloMemoria = " " + stage.substring(m) + " ";
                if (!rotuloMemoria.equals(memoria.getText())) memoria.setText(rotuloMemoria);
                stage = stage.substring(0, m).trim();
            }
            if (stage.startsWith("preview pronto")) {
                fluxoProgresso.concluir(agoraMs(), tarefa, "preview pronto", 450);
            } else {
                fluxoProgresso.atualizar(agoraMs(), tarefa, fracao, stage);
            }
            aplicarProgresso();
        } catch (RuntimeException ignored) {
            // linha malformada: ignora
        }
    }

    private JPanel consolePanel() {
        JButton clear = new JButton("Limpar");
        clear.addActionListener(e -> log.setText(""));
        JButton bigger = new JButton("A+");
        JButton smaller = new JButton("A-");
        bigger.addActionListener(e -> setLogFont(logFont + 1));
        smaller.addActionListener(e -> setLogFont(logFont - 1));
        JPanel bar = new JPanel(new FlowLayout(FlowLayout.LEFT, 6, 2));
        bar.add(new JLabel("Saída do motor"));
        bar.add(Box.createHorizontalStrut(8));
        bar.add(smaller);
        bar.add(bigger);
        bar.add(clear);
        JPanel p = new JPanel(new BorderLayout());
        p.add(bar, BorderLayout.NORTH);
        p.add(new JScrollPane(log), BorderLayout.CENTER);
        return p;
    }

    private void setLogFont(int px) {
        logFont = Math.max(8, Math.min(28, px));
        log.setFont(new Font(Font.MONOSPACED, Font.PLAIN, logFont));
        log.repaint();
    }

    private void append(String linha) {
        // lote: linha do motor nao vira um invokeLater e um
        // setCaretPosition por linha, que era layout a cada linha
        logQueue.add(linha);
        if (!logTimer.isRunning()) logTimer.start();
    }

    private void flushLog() {
        StringBuilder sb = new StringBuilder();
        String linha;
        int n = 0;
        while ((linha = logQueue.poll()) != null && n++ < 200) sb.append(linha).append('\n');
        if (sb.length() == 0) { logTimer.stop(); return; }
        log.append(sb.toString());
        if (log.getDocument().getLength() > 200_000) {
            try {
                log.getDocument().remove(0, 100_000);
            } catch (BadLocationException ignored) {
                // nada a fazer
            }
        }
        log.setCaretPosition(log.getDocument().getLength());
    }

    // ================================================================ painéis
    private JScrollPane settingsScroll() {
        JPanel p = new JPanel(new GridBagLayout());
        p.setBorder(new EmptyBorder(8, 8, 8, 8));
        int y = 0;
        y = section(p, "Mundo", y);
        y = row(p, "Arquivo .bin (vazio = fixture)", worldFileRow(), y);
        y = row(p, "", worldInfo, y);
        y = row(p, "Pasta do cache", cacheDir, y);
        y = section(p, "Shader (Ishtar, no servidor)", y);
        y = row(p, "Seed", seedRow(), y);
        JPanel horaRow = new JPanel(new BorderLayout(6, 0));
        horaRow.add(hora, BorderLayout.CENTER);
        horaRow.add(horaValor, BorderLayout.EAST);
        y = row(p, "Hora do sol", horaRow, y);
        y = row(p, "Camada", camada, y);
        y = row(p, "Gênero de nuvem (céu)", genero, y);
        y = row(p, "", aoVivo, y);
        y = row(p, "", animacaoAgua, y);
        y = row(p, "Velocidade do tempo da água", velocidadeTempo, y);
        y = row(p, "", goticulas, y);
        y = row(p, "Direção do vento (graus)", ventoDir, y);
        y = row(p, "Força do vento (m/s)", ventoForca, y);
        y = row(p, "Altura da onda (m)", alturaOnda, y);
        y = section(p, "Tempo atmosférico (nuvens candidatas)", y);
        y = row(p, "Preset de tempo", presetTempo, y);
        y = row(p, "Temperatura do ar (°C)", tempAr, y);
        y = row(p, "Umidade baixa", urBaixa, y);
        y = row(p, "Umidade média", urMedia, y);
        y = row(p, "Umidade alta", urAlta, y);
        y = row(p, "CAPE (J/kg)", cape, y);
        y = row(p, "Avançar tempo simulado (s)", dtSim, y);
        y = section(p, "Astronomia (céu da Ishtar)", y);
        y = row(p, "Preset de astronomia", presetAstro, y);
        y = row(p, "Tempo a mais no preset (dias)", astroDt, y);
        y = row(p, "Fase de rotação a mais (rad)", astroDfase, y);
        y = section(p, "Editor de céu", y);
        y = row(p, "Quantidade de sóis", nSois, y);
        y = row(p, "Quantidade de luas", nLuas, y);
        y = row(p, "Intensidade da galáxia", ganhoGalaxia, y);
        y = row(p, "Intensidade da nebulosa", ganhoNebulosa, y);
        y = row(p, "Intensidade das estrelas", ganhoEstrelas, y);
        y = row(p, "Intensidade do luar", ganhoLuar, y);
        y = row(p, "Exposição", exposicao, y);
        y = row(p, "Cor forte artística", corForte, y);
        y = section(p, "Relógio do simulador", y);
        y = row(p, "Velocidade do tempo (x)", relogioVelocidade, y);
        y = row(p, "", relogioPausado, y);
        y = row(p, "Passo de tempo simulado (s)", passoTempo, y);
        JLabel astroNota = new JLabel("<html>Com preset ativo, a efeméride manda<br>"
            + "no céu e todos os sóis somam sombra,<br>terreno, água e feixe. Desligada volta<br>a hora do sol. O relógio anda no preview<br>e a barra de status mostra a hora<br>simulada; o slider de hora é salto manual<br>quando muda. Passo e avançar tempo<br>valem uma vez por mudança de valor.<br>No 3D: P pausa o relógio, colchetes<br>mudam a velocidade, ponto avança<br>10 min simulados.</html>");
        astroNota.setForeground(Color.GRAY);
        y = row(p, "", astroNota, y);
        y = section(p, "Desempenho", y);
        y = row(p, "Núcleos do processador (fração)", nucleos, y);
        JLabel nucleosNota = new JLabel("<html>1/8, 1/4, 1/2, todos ou número.<br>"
            + "Limita geração, preview, céu, sombra,<br>fluxo e scatter. GPU fora do limite.<br>"
            + "Trocar reinicia o preview.</html>");
        nucleosNota.setForeground(Color.GRAY);
        y = row(p, "", nucleosNota, y);
        y = row(p, "Perfil CPU-only", perfilCpu, y);
        y = section(p, "Cidade do Marduk", y);
        y = row(p, "Estilo das cidades", mardukEstilo, y);
        y = row(p, "", gerarCidadesRow(), y);
        y = row(p, "Pasta, OBJ, BIN ou JSON (vazio desliga)", mardukRow(), y);
        JLabel mardukNota = new JLabel("<html>Cidade gerada para este mundo, com<br>"
            + "--bin no Marduk, entra assentada no<br>"
            + "terreno real no Jogar 3D. Cidade<br>"
            + "generica vai para o spawn. Material<br>"
            + "da Ishtar por nome do MTL, LOD e corte<br>"
            + "por assentamento. Aceita a pasta do<br>"
            + "gerador, a pasta saida, cidade.obj,<br>"
            + "cidade-lod1.obj, cidade.bin e<br>"
            + "manifesto.json. Camera inicial na<br>"
            + "capital: minimapa e bussola embaixo,<br>"
            + "clique no assentamento teleporta,<br>"
            + "T cicla e teclas 1..9 vao direto.</html>");
        mardukNota.setForeground(Color.GRAY);
        y = row(p, "", mardukNota, y);
        y = section(p, "Visualização 3D", y);
        y = row(p, "Malha máxima (vértices)", mesh, y);
        y = row(p, "Distância de vista (m, 0 = auto)", view, y);
        y = row(p, "Janela (largura x altura)", sizeRow(), y);
        y = section(p, "Jogador", y);
        y = row(p, "Velocidade de caminhada (m/s)", speed, y);
        y = row(p, "", walk, y);
        JLabel controles = new JLabel("<html>WASD move, Shift corre, Espaço pula/sobe,<br>"
            + "Ctrl desce/agacha, F alterna andar/voar,<br>roda muda a velocidade, clique captura<br>"
            + "o mouse, Esc libera/sai. Com cidade do<br>"
            + "Marduk: T cicla assentamentos, 1..9 direto</html>");
        controles.setForeground(Color.GRAY);
        y = row(p, "Controles 3D", controles, y);
        y = section(p, "Motor", y);
        y = row(p, "Executável eet", binaryRow(), y);
        GridBagConstraints c = new GridBagConstraints();
        c.gridx = 0;
        c.gridy = y;
        c.weighty = 1;
        p.add(Box.createVerticalGlue(), c);
        p.setPreferredSize(new Dimension(430, p.getPreferredSize().height));
        JScrollPane sc = new JScrollPane(p);
        sc.setBorder(BorderFactory.createTitledBorder("Configurações"));
        sc.getVerticalScrollBar().setUnitIncrement(18);
        sc.setHorizontalScrollBarPolicy(ScrollPaneConstants.HORIZONTAL_SCROLLBAR_NEVER);
        return sc;
    }

    private JPanel seedRow() {
        rndSeed.setToolTipText("Sortear uma seed nova");
        rndSeed.addActionListener(e -> seed.setValue(
            ThreadLocalRandom.current().nextLong(0L, 4_294_967_296L)));
        JPanel p = new JPanel(new BorderLayout(6, 0));
        p.add(seed, BorderLayout.CENTER);
        p.add(rndSeed, BorderLayout.EAST);
        return p;
    }

    private JPanel sizeRow() {
        JPanel p = new JPanel(new FlowLayout(FlowLayout.LEFT, 4, 0));
        width.setPreferredSize(new Dimension(105, 26));
        height.setPreferredSize(new Dimension(105, 26));
        p.add(width);
        p.add(new JLabel("x"));
        p.add(height);
        return p;
    }

    private JPanel worldFileRow() {
        JButton pick = new JButton("...");
        pick.setToolTipText("Escolher o .bin do mundo à mão, começando na pasta do cache");
        pick.addActionListener(e -> {
            Path start = Files.isDirectory(cachePath()) ? cachePath() : Path.of(".");
            JFileChooser fc = new JFileChooser(start.toFile());
            fc.setFileFilter(new FileNameExtensionFilter("Mundo (.bin)", "bin"));
            if (fc.showOpenDialog(this) == JFileChooser.APPROVE_OPTION) {
                worldFile.setText(fc.getSelectedFile().getAbsolutePath());
                append("mundo escolhido: " + fc.getSelectedFile().getName());
                validateWorld();
            }
        });
        JButton auto = new JButton("Auto");
        auto.setToolTipText("Limpar: voltar para a fixture sintética do EET");
        auto.addActionListener(e -> {
            worldFile.setText("");
            validateWorld();
        });
        worldFile.setToolTipText("Vazio: o EET usa a fixture sintética. Preenchido: carrega "
            + "exatamente este .bin do Enki, no mapa e no 3D.");
        JPanel p = new JPanel(new BorderLayout(6, 0));
        p.add(worldFile, BorderLayout.CENTER);
        JPanel btns = new JPanel(new FlowLayout(FlowLayout.LEFT, 4, 0));
        btns.add(pick);
        btns.add(auto);
        p.add(btns, BorderLayout.EAST);
        return p;
    }

    private JPanel gerarCidadesRow() {
        JButton b = new JButton("Gerar cidades e jogar");
        b.setToolTipText("Gera assentamentos para o mundo selecionado e abre o 3D");
        b.addActionListener(e -> gerarCidadesEJogar());
        JPanel p = new JPanel(new BorderLayout());
        p.add(b, BorderLayout.CENTER);
        return p;
    }

    /** Acha o Marduk ao lado do EET, sem o usuario cacar pasta. */
    private Path pastaMarduk() {
        List<Path> candidatos = new ArrayList<>();
        String env = System.getenv("MARDUK_HOME");
        if (env != null && !env.isBlank()) candidatos.add(Path.of(env));
        Path atual = Path.of("").toAbsolutePath();
        candidatos.add(atual.resolveSibling("Marduk-Open-Structures-Generator"));
        candidatos.add(atual.resolveSibling("marduk-structures"));
        candidatos.add(atual.resolve("Marduk-Open-Structures-Generator"));
        String cidade = marduk.getText().trim();
        if (!cidade.isEmpty()) {
            Path c = Path.of(cidade).toAbsolutePath();
            for (Path q = c; q != null; q = q.getParent()) candidatos.add(q);
        }
        for (Path c : candidatos) {
            if (Files.isRegularFile(c.resolve("run.sh"))
                && Files.isRegularFile(c.resolve("dados/pesos.csv"))) return c;
        }
        return null;
    }

    /** Um clique: Marduk gera para o mundo selecionado, o campo
     *  da cidade preenche sozinho e o Jogar 3D abre em seguida. */
    private void gerarCidadesEJogar() {
        if (rodando) {
            append("ja tem processo rodando, pare antes de gerar cidades");
            return;
        }
        if (!validateBinary() || !validateWorld()) return;
        String mundo = worldFile.getText().trim();
        if (mundo.isEmpty()) {
            append("erro: escolha um mundo .bin na aba Mundos ou em Arquivo .bin antes de gerar cidades");
            return;
        }
        Path pasta = pastaMarduk();
        if (pasta == null) {
            append("erro: Marduk nao encontrado ao lado do EET. Clone "
                + "Marduk-Open-Structures-Generator ao lado ou aponte MARDUK_HOME");
            return;
        }
        String nomeMundo = Path.of(mundo).getFileName().toString().replaceAll("[^A-Za-z0-9._-]", "_");
        Path saida = cachePath().resolve("marduk")
            .resolve(nomeMundo + "-seed" + num(seed).longValue()
                + "-" + String.valueOf(mardukEstilo.getSelectedItem()));
        try {
            Files.createDirectories(saida);
        } catch (IOException e) {
            append("erro criando pasta das cidades: " + e.getMessage());
            return;
        }
        List<String> comando = new ArrayList<>();
        comando.add(pasta.resolve("run.sh").toString());
        comando.add("gerar");
        comando.add("--bin");
        comando.add(Path.of(mundo).toAbsolutePath().toString());
        comando.add("--semente");
        comando.add(String.valueOf(num(seed).longValue()));
        comando.add("--estilo");
        comando.add(String.valueOf(mardukEstilo.getSelectedItem()));
        comando.add("--nucleos");
        comando.add(String.valueOf(nucleos.getSelectedItem()));
        comando.add("--saida");
        comando.add(saida.toAbsolutePath().toString());
        append("gerando cidades do Marduk para " + nomeMundo + ", depois abro o 3D sozinho");
        startEngine(comando, "cidades do Marduk", () -> {
            marduk.setText(saida.toAbsolutePath().toString());
            collect();
            saveConfig();
            append("cidades prontas em " + saida + ", abrindo o 3D com minimapa e bussola");
            jogar3d();
        });
    }

    private JPanel mardukRow() {
        JButton pick = new JButton("...");
        pick.setToolTipText("Escolher a pasta do Marduk, a pasta saida, cidade.obj, "
            + "cidade-lod1.obj, cidade.bin ou manifesto.json");
        pick.addActionListener(e -> {
            JFileChooser fc = new JFileChooser(Path.of(".").toFile());
            fc.setFileSelectionMode(JFileChooser.FILES_AND_DIRECTORIES);
            fc.setAcceptAllFileFilterUsed(false);
            fc.setFileFilter(new FileNameExtensionFilter(
                "Cidade do Marduk (pasta, .obj, .bin, .json)", "obj", "bin", "json"));
            if (fc.showOpenDialog(this) == JFileChooser.APPROVE_OPTION) {
                marduk.setText(fc.getSelectedFile().getAbsolutePath());
                append("cidade do Marduk: " + fc.getSelectedFile().getName());
            }
        });
        JButton limpar = new JButton("Limpar");
        limpar.setToolTipText("Desligar a cidade do Marduk no Jogar 3D");
        limpar.addActionListener(e -> marduk.setText(""));
        marduk.setToolTipText("Vazio: sem cidade. Preenchido: o Jogar 3D recebe "
            + "--marduk com este caminho, pasta, cidade.obj, cidade-lod1.obj, "
            + "cidade.bin ou manifesto.json. Cidade gerada para este mundo entra "
            + "assentada no terreno real e a camera nasce na capital, T cicla "
            + "assentamentos e 1..9 vao direto; generica vai para o spawn.");
        JPanel p = new JPanel(new BorderLayout(6, 0));
        p.add(marduk, BorderLayout.CENTER);
        JPanel btns = new JPanel(new FlowLayout(FlowLayout.LEFT, 4, 0));
        btns.add(pick);
        btns.add(limpar);
        p.add(btns, BorderLayout.EAST);
        return p;
    }

    private JPanel binaryRow() {
        JButton pick = new JButton("...");
        pick.setToolTipText("Escolher o executável eet compilado");
        pick.addActionListener(e -> {
            JFileChooser fc = new JFileChooser(Path.of(".").toFile());
            if (fc.showOpenDialog(this) == JFileChooser.APPROVE_OPTION) {
                binary.setText(fc.getSelectedFile().getAbsolutePath());
            }
        });
        JPanel p = new JPanel(new BorderLayout(6, 0));
        p.add(binary, BorderLayout.CENTER);
        p.add(pick, BorderLayout.EAST);
        return p;
    }

    private JPanel mapTab() {
        camada.addActionListener(e -> mostrarCamada());
        JButton open = new JButton("Abrir...");
        open.setToolTipText("Abrir uma imagem de camada .png de fora");
        open.addActionListener(e -> openLayerFile());
        JButton reload = new JButton("Recarregar");
        reload.addActionListener(e -> refreshLayers());
        JButton detach = new JButton("Janela");
        detach.setToolTipText("Abrir a camada numa janela separada (redimensionável)");
        detach.addActionListener(e -> toggleMapWindow());
        JButton savePng = new JButton("Salvar PNG...");
        savePng.setToolTipText("Copiar a camada atual para um arquivo escolhido");
        savePng.addActionListener(e -> saveLayerCopy());
        JButton zoomFit = new JButton("Ajustar");
        zoomFit.addActionListener(e -> mapView.setZoom(0));
        JButton zoom100 = new JButton("100%");
        zoom100.addActionListener(e -> mapView.setZoom(1.0));
        layerTable.setFillsViewportHeight(true);
        layerTable.setSelectionMode(ListSelectionModel.SINGLE_SELECTION);
        layerTable.getSelectionModel().addListSelectionListener(e -> {
            if (e.getValueIsAdjusting()) return;
            int r = layerTable.getSelectedRow();
            if (r >= 0) {
                camada.setSelectedItem(String.valueOf(layerModel.getValueAt(r, 0)));
                mostrarCamada();
            }
        });
        JPanel bar = new JPanel(new FlowLayout(FlowLayout.LEFT, 6, 2));
        bar.add(open);
        bar.add(reload);
        bar.add(detach);
        bar.add(savePng);
        bar.add(zoomFit);
        bar.add(zoom100);
        JPanel left = new JPanel(new BorderLayout(4, 4));
        left.add(bar, BorderLayout.NORTH);
        left.add(new JScrollPane(layerTable), BorderLayout.CENTER);
        JSplitPane sp = new JSplitPane(JSplitPane.HORIZONTAL_SPLIT, left, mapView);
        sp.setResizeWeight(0.38);
        sp.setDividerLocation(360);
        JPanel p = new JPanel(new BorderLayout());
        p.add(sp, BorderLayout.CENTER);
        JPanel foot = new JPanel(new BorderLayout());
        JLabel hint = new JLabel("  (arraste um .bin ou .png para cá; duplo clique na aba Mundos usa o mundo)");
        hint.setForeground(Color.GRAY);
        mapSummary.setForeground(Color.GRAY);
        mapSummary.setBorder(new EmptyBorder(0, 6, 0, 6));
        foot.add(hint, BorderLayout.WEST);
        foot.add(mapSummary, BorderLayout.EAST);
        p.add(foot, BorderLayout.SOUTH);
        return p;
    }

    private JPanel worldsTab() {
        worldList.setCellRenderer(new DefaultListCellRenderer() {
            @Override
            public Component getListCellRendererComponent(JList<?> l, Object v, int i, boolean sel, boolean foc) {
                super.getListCellRendererComponent(l, v, i, sel, foc);
                Path f = (Path) v;
                setText(worldInfoCache.computeIfAbsent(f, k -> {
                    try {
                        long mb = Files.size(k) / (1024 * 1024);
                        return k.getFileName() + "   ·   " + mb + " MB   ·   "
                            + Files.getLastModifiedTime(k).toString().replace('T', ' ').substring(0, 16);
                    } catch (IOException e) {
                        return k.getFileName().toString();
                    }
                }));
                return this;
            }
        });
        worldList.setSelectionMode(ListSelectionModel.MULTIPLE_INTERVAL_SELECTION);
        JButton refresh = new JButton("Atualizar");
        JButton use = new JButton("Usar selecionado");
        JButton playSel = new JButton("Jogar 3D selecionado");
        JButton delete = new JButton("Apagar selecionado");
        refresh.addActionListener(e -> refreshWorlds());
        use.addActionListener(e -> useSelectedWorld(true));
        playSel.setToolTipText("Abrir o mundo selecionado em 3D, com o movimento do Enki");
        playSel.addActionListener(e -> {
            Path f = worldList.getSelectedValue();
            if (f == null) return;
            worldFile.setText(f.toAbsolutePath().toString());
            validateWorld();
            jogar3d();
        });
        delete.addActionListener(e -> deleteSelectedWorld());
        worldList.addMouseListener(new MouseAdapter() {
            @Override public void mouseClicked(MouseEvent e) {
                if (e.getClickCount() == 2) useSelectedWorld(true);
            }
        });
        worldList.addKeyListener(new KeyAdapter() {
            @Override public void keyPressed(KeyEvent e) {
                if (e.getKeyCode() == KeyEvent.VK_ENTER) useSelectedWorld(true);
                if (e.getKeyCode() == KeyEvent.VK_DELETE) deleteSelectedWorld();
            }
        });
        worldList.addListSelectionListener(e -> {
            if (!e.getValueIsAdjusting()) updateWorldSummary();
        });
        worldFilter.setToolTipText("Filtra os mundos pelo nome");
        worldFilter.getDocument().addDocumentListener(new DocumentListener() {
            private void apply() { applyWorldFilter(); }
            @Override public void insertUpdate(DocumentEvent e) { apply(); }
            @Override public void removeUpdate(DocumentEvent e) { apply(); }
            @Override public void changedUpdate(DocumentEvent e) { apply(); }
        });
        JPanel bar = new JPanel(new FlowLayout(FlowLayout.LEFT, 8, 6));
        bar.add(new JLabel("Filtrar:"));
        worldFilter.setColumns(14);
        bar.add(worldFilter);
        bar.add(refresh);
        bar.add(use);
        bar.add(playSel);
        bar.add(delete);
        JPanel p = new JPanel(new BorderLayout());
        p.add(new JScrollPane(worldList), BorderLayout.CENTER);
        JPanel south = new JPanel(new BorderLayout());
        south.add(bar, BorderLayout.CENTER);
        worldSummary.setForeground(Color.GRAY);
        worldSummary.setBorder(new EmptyBorder(0, 8, 4, 8));
        south.add(worldSummary, BorderLayout.SOUTH);
        p.add(south, BorderLayout.SOUTH);
        return p;
    }

    private JPanel natureTab() {
        plantSpecies.addActionListener(e -> regenPlant());
        plantAge.addChangeListener(e -> {
            if (!plantAge.getValueIsAdjusting()) regenPlant();
        });
        JButton regen = new JButton("Gerar de novo");
        regen.addActionListener(e -> regenPlant());
        JPanel bar = new JPanel(new FlowLayout(FlowLayout.LEFT, 6, 4));
        bar.add(new JLabel("Espécie:"));
        bar.add(plantSpecies);
        bar.add(new JLabel("Idade:"));
        plantAge.setPreferredSize(new Dimension(160, 24));
        plantAge.setPaintTicks(true);
        plantAge.setMajorTickSpacing(30);
        bar.add(plantAge);
        bar.add(regen);
        bar.add(plantInfo);
        JPanel p = new JPanel(new BorderLayout());
        p.add(bar, BorderLayout.NORTH);
        p.add(plantView, BorderLayout.CENTER);
        return p;
    }

    private JPanel advancedTab() {
        tuneTable.setRowSorter(tuneSorter);
        tuneTable.setFillsViewportHeight(true);
        tuneTable.getColumnModel().getColumn(2).setPreferredWidth(140);
        tuneFilter.setToolTipText("Filtra por grupo ou nome");
        tuneFilter.getDocument().addDocumentListener(new DocumentListener() {
            private void apply() {
                String q = tuneFilter.getText().trim();
                tuneSorter.setRowFilter(q.isEmpty() ? null
                    : RowFilter.regexFilter("(?i)" + Pattern.quote(q)));
            }
            @Override public void insertUpdate(DocumentEvent e) { apply(); }
            @Override public void removeUpdate(DocumentEvent e) { apply(); }
            @Override public void changedUpdate(DocumentEvent e) { apply(); }
        });
        JButton reload = new JButton("Recarregar do motor");
        reload.addActionListener(e -> loadTuning(true));
        JButton reset = new JButton("Restaurar padrões");
        reset.addActionListener(e -> {
            for (int r = 0; r < tuneModel.getRowCount(); r++) {
                tuneModel.setValueAt(tuneModel.getValueAt(r, 3), r, 2);
            }
        });
        JPanel bar = new JPanel(new FlowLayout(FlowLayout.LEFT, 6, 2));
        bar.add(new JLabel("Filtrar:"));
        tuneFilter.setColumns(18);
        bar.add(tuneFilter);
        bar.add(reload);
        bar.add(reset);
        JPanel p = new JPanel(new BorderLayout());
        p.add(bar, BorderLayout.NORTH);
        p.add(new JScrollPane(tuneTable), BorderLayout.CENTER);
        JLabel hint = new JLabel("  (ajustes do Enki, passados como --set ao Jogar 3D e aos mapas; "
            + "valor igual ao padrão não é passado)");
        hint.setForeground(Color.GRAY);
        p.add(hint, BorderLayout.SOUTH);
        return p;
    }

    // ================================================================ mundos
    private Path cachePath() {
        String t = cacheDir.getText().trim();
        return Path.of(t.isEmpty() ? "cache" : t);
    }

    static List<Path> listarMundos(Path cache, String filtro) {
        List<Path> out = new ArrayList<>();
        String q = filtro == null ? "" : filtro.trim().toLowerCase(Locale.ROOT);
        try (Stream<Path> st = Files.list(cache)) {
            st.filter(f -> f.getFileName().toString().startsWith("world_")
                    && f.getFileName().toString().endsWith(".bin"))
                .filter(f -> q.isEmpty() || f.getFileName().toString().toLowerCase(Locale.ROOT).contains(q))
                .sorted(Comparator.comparing(f -> f.getFileName().toString()))
                .forEach(out::add);
        } catch (IOException ignored) {
            // pasta ainda não existe: nenhum mundo salvo
        }
        return out;
    }

    private void refreshWorlds() {
        worldInfoCache.clear();
        allWorlds = listarMundos(cachePath(), "");
        applyWorldFilter();
    }

    private void applyWorldFilter() {
        String q = worldFilter.getText().trim().toLowerCase(Locale.ROOT);
        worlds.clear();
        allWorlds.stream()
            .filter(f -> q.isEmpty() || f.getFileName().toString().toLowerCase(Locale.ROOT).contains(q))
            .forEach(worlds::addElement);
        updateWorldSummary();
    }

    private void updateWorldSummary() {
        long bytes = 0;
        for (Path f : allWorlds) {
            try { bytes += Files.size(f); } catch (IOException ignored) { }
        }
        Path sel = worldList.getSelectedValue();
        worldSummary.setText(allWorlds.size() + " mundo(s) em " + cachePath() + ", "
            + (bytes / (1024 * 1024)) + " MB no total"
            + (sel == null ? "" : ", selecionado: " + sel.getFileName()));
    }

    private void useSelectedWorld(boolean renderizarDepois) {
        Path f = worldList.getSelectedValue();
        if (f == null) return;
        worldFile.setText(f.toAbsolutePath().toString());
        append("mundo escolhido: " + f.getFileName() + " (Configurações > Arquivo .bin)");
        validateWorld();
        if (renderizarDepois) renderizar();
    }

    private void deleteSelectedWorld() {
        List<Path> sel = worldList.getSelectedValuesList();
        if (sel.isEmpty()) return;
        int ok = JOptionPane.showConfirmDialog(this,
            "Apagar " + sel.size() + " mundo(s) do cache? Eles serão gerados de novo na próxima vez.",
            "Apagar", JOptionPane.OK_CANCEL_OPTION);
        if (ok != JOptionPane.OK_OPTION) return;
        for (Path f : sel) {
            try {
                Files.deleteIfExists(f);
                append("apagado: " + f.getFileName());
            } catch (IOException e) {
                append("não consegui apagar " + f.getFileName() + ": " + e.getMessage());
            }
        }
        refreshWorlds();
    }

    // ================================================================ validação
    /** Confere o .bin antes de rodar: existe, assinatura TMNKWRLD, tamanho. */
    private boolean validateWorld() {
        String mundo = worldFile.getText().trim();
        if (mundo.isEmpty()) {
            worldInfo.setText("fixture sintética do EET (não é saída do Enki)");
            worldInfo.setForeground(Color.GRAY);
            return true;
        }
        Path f = Path.of(mundo);
        if (!Files.isRegularFile(f)) {
            worldInfo.setText("arquivo não encontrado");
            worldInfo.setForeground(Color.RED);
            return false;
        }
        try (InputStream in = Files.newInputStream(f)) {
            byte[] head = in.readNBytes(36);
            String sig = new String(head, 0, Math.min(8, head.length), StandardCharsets.US_ASCII);
            if (!"TMNKWRLD".equals(sig)) {
                worldInfo.setText("assinatura inválida, não é .bin do Enki");
                worldInfo.setForeground(Color.RED);
                return false;
            }
            long mb = Files.size(f) / (1024 * 1024);
            worldInfo.setText(f.getFileName() + ", " + mb + " MB, TMNKWRLD ok");
            worldInfo.setForeground(new Color(0, 128, 0));
            return true;
        } catch (IOException e) {
            worldInfo.setText("não consegui ler: " + e.getMessage());
            worldInfo.setForeground(Color.RED);
            return false;
        }
    }

    private boolean validateBinary() {
        String b = binary.getText().trim();
        if (b.isEmpty()) {
            append("erro: campo Executável eet vazio. Confira o campo \"Executável eet\".");
            status.setText(" executável não configurado");
            return false;
        }
        Path f = Path.of(b);
        if (f.getParent() != null && !Files.isRegularFile(f)) {
            append("erro: executável não encontrado: " + b);
            append("Confira o campo \"Executável eet\" (compile com ./run.sh).");
            status.setText(" executável não encontrado");
            return false;
        }
        return true;
    }

    // ================================================================ motor assíncrono
    private void setRunning(boolean r) {
        rodando = r;
        play.setEnabled(!r);
        render.setEnabled(!r);
        maps.setEnabled(!r);
        stop.setEnabled(r);
        status.setText(r ? " rodando..." : " pronto");
    }

    private void stopProcess() {
        Process p = processo;
        if (p != null && p.isAlive()) {
            p.destroy();
            append("processo encerrado pelo botão Parar");
        }
        if (previewProcess != null && previewProcess.isAlive()) {
            previewProcess.destroy();
            previewProcess = null;
            previewIn = null;
            previewWorld = null;
            previewBusy = false;
            previewPending = null;
            append("preview encerrado pelo botão Parar, reinicia no próximo render");
        }
        stop.setEnabled(false);
        fluxoProgresso.cancelar();
        aplicarProgresso();
    }

    /** Roda o motor sem travar a interface, como o ProcessEngine do Enki. */
    private void startEngine(List<String> comando, String rotulo, Runnable aoTerminar) {
        if (rodando) {
            append("já tem processo rodando, pare antes de começar outro");
            return;
        }
        collect();
        saveConfig();
        setRunning(true);
        fluxoProgresso.iniciar(agoraMs(), "motor", rotulo, true);
        aplicarProgresso();
        append("$ " + String.join(" ", comando));
        Thread t = new Thread(() -> {
            int codigo = -1;
            try {
                Process p = new ProcessBuilder(comando).redirectErrorStream(true).start();
                processo = p;
                try (BufferedReader r = new BufferedReader(
                        new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
                    String linha;
                    while ((linha = r.readLine()) != null) {
                        String l = linha;
                        if (l.startsWith("PROGRESS ")) filaProgresso("motor", l);
                        else SwingUtilities.invokeLater(() -> append(l));
                    }
                }
                codigo = p.waitFor();
            } catch (IOException e) {
                SwingUtilities.invokeLater(() -> {
                    append("erro ao iniciar: " + e.getMessage());
                    append("Confira o campo \"Executável eet\" (o binário compilado).");
                });
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
            int cod = codigo;
            SwingUtilities.invokeLater(() -> {
                processo = null;
                setRunning(false);
                if (cod == 0) fluxoProgresso.concluir(agoraMs(), "motor", rotulo + " pronto", 0);
                else fluxoProgresso.falhar(agoraMs(), "motor", rotulo + " falhou");
                aplicarProgresso();
                append(rotulo + " terminou com código " + cod);
                refreshWorlds();
                if (cod == 0 && aoTerminar != null) aoTerminar.run();
            });
        }, "eet-motor");
        t.setDaemon(true);
        t.start();
    }

    private void startEngine(List<String> comando, String rotulo) {
        startEngine(comando, rotulo, null);
    }

    private boolean tempoAtivo() {
        return !"manual".equals(String.valueOf(presetTempo.getSelectedItem()));
    }

    private void adicionarTempo(List<String> comando) {
        if (!tempoAtivo()) return;
        comando.add("--tempo-atm");
        comando.add(String.valueOf(presetTempo.getSelectedItem()));
        comando.add("--temp");
        comando.add(String.format(Locale.ROOT, "%.1f", num(tempAr).doubleValue()));
        comando.add("--ur-baixa");
        comando.add(String.format(Locale.ROOT, "%.2f", num(urBaixa).doubleValue()));
        comando.add("--ur-media");
        comando.add(String.format(Locale.ROOT, "%.2f", num(urMedia).doubleValue()));
        comando.add("--ur-alta");
        comando.add(String.format(Locale.ROOT, "%.2f", num(urAlta).doubleValue()));
        comando.add("--cape");
        comando.add(String.format(Locale.ROOT, "%.0f", num(cape).doubleValue()));
        if (num(dtSim).doubleValue() > 0) {
            comando.add("--dt-sim");
            comando.add(String.format(Locale.ROOT, "%.0f", num(dtSim).doubleValue()));
        }
    }

    private boolean astroAtivo() {
        return !"desligada".equals(String.valueOf(presetAstro.getSelectedItem()));
    }

    private void adicionarAstro(List<String> comando) {
        if (!astroAtivo()) return;
        comando.add("--astronomia");
        comando.add(String.valueOf(presetAstro.getSelectedItem()));
        comando.add("--astro-dt");
        comando.add(String.format(Locale.ROOT, "%.3f", num(astroDt).doubleValue()));
        comando.add("--astro-dfase");
        comando.add(String.format(Locale.ROOT, "%.4f", num(astroDfase).doubleValue()));
        comando.add("--sois");
        comando.add(String.valueOf(num(nSois).intValue()));
        comando.add("--luas");
        comando.add(String.valueOf(num(nLuas).intValue()));
        comando.add("--astro-ganho-galaxia");
        comando.add(String.format(Locale.ROOT, "%.4f", num(ganhoGalaxia).doubleValue()));
        comando.add("--astro-ganho-nebulosa");
        comando.add(String.format(Locale.ROOT, "%.4f", num(ganhoNebulosa).doubleValue()));
        comando.add("--ganho-estrelas");
        comando.add(String.format(Locale.ROOT, "%.4f", num(ganhoEstrelas).doubleValue()));
        comando.add("--ganho-luar");
        comando.add(String.format(Locale.ROOT, "%.4f", num(ganhoLuar).doubleValue()));
        comando.add("--exposicao");
        comando.add(String.format(Locale.ROOT, "%.4f", num(exposicao).doubleValue()));
        comando.add("--cor-forte");
        comando.add(String.format(Locale.ROOT, "%.4f", num(corForte).doubleValue()));
    }

    private void adicionarNucleos(List<String> comando) {
        comando.add("--nucleos");
        comando.add(String.valueOf(nucleos.getSelectedItem()).trim());
    }

    private void adicionarRelogio(List<String> comando) {
        comando.add("--relogio-velocidade");
        comando.add(String.format(Locale.ROOT, "%.0f", num(relogioVelocidade).doubleValue()));
        if (relogioPausado.isSelected()) comando.add("--relogio-pausado");
        comando.add("--passo-tempo");
        comando.add(String.format(Locale.ROOT, "%.0f", num(passoTempo).doubleValue()));
    }

    private List<String> comandoRender(Path saida) {
        List<String> comando = new ArrayList<>();
        comando.add(binary.getText().trim());
        comando.add("render");
        String mundo = worldFile.getText().trim();
        if (!mundo.isEmpty()) {
            comando.add("--bin");
            comando.add(mundo);
        }
        comando.add("--seed");
        comando.add(String.valueOf(num(seed).longValue()));
        comando.add("--hora");
        comando.add(String.format(Locale.ROOT, "%.1f", hora.getValue() / 10.0));
        comando.add("--genero");
        comando.add(tempoAtivo() ? "tempo" : String.valueOf(genero.getSelectedItem()));
        adicionarTempo(comando);
        adicionarAstro(comando);
        adicionarNucleos(comando);
        comando.add("--out");
        comando.add(saida.toString());
        return comando;
    }

    /** Comando do app do Enki delegado: run, map, shot, com as opções dela. */
    private List<String> comandoEnki(String cmd) {
        collectTuning();
        List<String> comando = new ArrayList<>();
        comando.add(binary.getText().trim());
        comando.add(cmd);
        String mundo = worldFile.getText().trim();
        if (!mundo.isEmpty()) {
            comando.add("--world-file");
            comando.add(mundo);
        } else {
            comando.add("--seed");
            comando.add(String.valueOf(num(seed).longValue()));
            comando.add("--cache");
            comando.add(cachePath().toString());
        }
        comando.add("--mesh");
        comando.add(String.valueOf(num(mesh).intValue()));
        if (num(view).doubleValue() > 0) {
            comando.add("--view");
            comando.add(String.format(Locale.ROOT, "%.0f", num(view).doubleValue()));
        }
        comando.add("--speed");
        comando.add(String.format(Locale.ROOT, "%.1f", num(speed).doubleValue()));
        comando.add("--w");
        comando.add(String.valueOf(num(width).intValue()));
        comando.add("--h");
        comando.add(String.valueOf(num(height).intValue()));
        if (walk.isSelected()) comando.add("--walk");
        String cidadeMarduk = marduk.getText().trim();
        if (!cidadeMarduk.isEmpty()) {
            comando.add("--marduk");
            comando.add(cidadeMarduk);
        }
        tuning.forEach((k, v) -> {
            comando.add("--set");
            comando.add(k + "=" + v);
        });
        return comando;
    }

    /** Jogar 3D do EET: jogar3d com seed e hora da interface, mundo e
     *  scatter do Enki, cor, água e céu da Ishtar dentro do render dela. */
    private List<String> comandoJogar3d() {
        collectTuning();
        List<String> comando = new ArrayList<>();
        comando.add(binary.getText().trim());
        comando.add("jogar3d");
        String mundo = worldFile.getText().trim();
        if (!mundo.isEmpty()) {
            comando.add("--world-file");
            comando.add(mundo);
        }
        comando.add("--seed");
        comando.add(String.valueOf(num(seed).longValue()));
        comando.add("--hora");
        comando.add(String.format(Locale.ROOT, "%.1f", hora.getValue() / 10.0));
        comando.add("--genero");
        comando.add(tempoAtivo() ? "tempo" : String.valueOf(genero.getSelectedItem()));
        adicionarTempo(comando);
        adicionarAstro(comando);
        adicionarRelogio(comando);
        adicionarNucleos(comando);
        comando.add("--mesh");
        comando.add(String.valueOf(num(mesh).intValue()));
        if (num(view).doubleValue() > 0) {
            comando.add("--view");
            comando.add(String.format(Locale.ROOT, "%.0f", num(view).doubleValue()));
        }
        comando.add("--speed");
        comando.add(String.format(Locale.ROOT, "%.1f", num(speed).doubleValue()));
        comando.add("--w");
        comando.add(String.valueOf(num(width).intValue()));
        comando.add("--h");
        comando.add(String.valueOf(num(height).intValue()));
        if (walk.isSelected()) comando.add("--walk");
        comando.add(animacaoAgua.isSelected() ? "--animacao" : "--sem-animacao");
        comando.add("--velocidade-tempo");
        comando.add(String.format(Locale.ROOT, "%.2f", num(velocidadeTempo).doubleValue()));
        comando.add(goticulas.isSelected() ? "--goticulas" : "--sem-goticulas");
        String cidadeMarduk = marduk.getText().trim();
        if (!cidadeMarduk.isEmpty()) {
            comando.add("--marduk");
            comando.add(cidadeMarduk);
        }
        comando.add("--vento-dir");
        comando.add(String.format(Locale.ROOT, "%.1f", num(ventoDir).doubleValue()));
        comando.add("--vento-forca");
        comando.add(String.format(Locale.ROOT, "%.2f", num(ventoForca).doubleValue()));
        comando.add("--altura-onda");
        comando.add(String.format(Locale.ROOT, "%.3f", num(alturaOnda).doubleValue()));
        tuning.forEach((k, v) -> {
            comando.add("--set");
            comando.add(k + "=" + v);
        });
        return comando;
    }

    private void jogar3d() {
        if (!validateBinary() || !validateWorld()) return;
        append("abrindo o mundo em 3D com Ishtar dentro e árvores do scatter do Enki. "
            + "WASD move, Shift corre, Espaço pula/sobe, "
            + "Ctrl desce, F alterna andar/voar, roda muda a velocidade, "
            + "clique captura o mouse, Esc libera/sai.");
        startEngine(comandoJogar3d(), "3D");
    }

    private void fotoCpu() {
        if (!validateWorld()) return;
        List<String> comando = new ArrayList<>();
        comando.add("./run.sh");
        comando.add("cpu-shot");
        String mundo = worldFile.getText().trim();
        if (!mundo.isEmpty()) { comando.add("--bin"); comando.add(mundo); }
        String cidade = marduk.getText().trim();
        if (!cidade.isEmpty()) { comando.add("--cidade"); comando.add(cidade); }
        comando.add("--perfil");
        comando.add(String.valueOf(perfilCpu.getSelectedItem()));
        comando.add("--hora");
        comando.add(String.format(Locale.ROOT, "%.1f", hora.getValue() / 10.0));
        comando.add("--out");
        comando.add("amostras/cpu-interface.png");
        append("foto CPU-only no perfil " + perfilCpu.getSelectedItem()
            + ", sem GPU, em amostras/cpu-interface.png");
        startEngine(comando, "CPU-only");
    }

    private void renderizar() {
        if (rodando) return;
        if (!validateBinary() || !validateWorld()) return;
        String camadaAtual = String.valueOf(camada.getSelectedItem());
        pedirPreview(camadaAtual);
    }

    /** Preview sob demanda: so a camada visivel, em 512, pelo
     *  servidor persistente. Mudanca durante um pedido vira
     *  pendente e so a ultima vale. */
    private void pedirPreview(String camadaAtual) {
        try {
            if (pastaRender == null) pastaRender = Files.createTempDirectory("eet-render");
            ensurePreviewServer();
        } catch (IOException e) {
            append("erro: " + e.getMessage());
            return;
        }
        String pedido = "render " + (++previewSeq) + " " + camadaAtual + " "
            + num(seed).longValue() + " "
            + String.format(Locale.ROOT, "%.1f", hora.getValue() / 10.0) + " "
            + (tempoAtivo() ? "tempo" : genero.getSelectedItem())
            + " 384 " + pastaRender + " "
            + String.format(Locale.ROOT, "%.3f", tempoAgua)
            + " " + (tempoAtivo() ? presetTempo.getSelectedItem() : "-")
            + String.format(Locale.ROOT, " %.1f %.2f %.2f %.2f %.0f %.0f",
                num(tempAr).doubleValue(), num(urBaixa).doubleValue(),
                num(urMedia).doubleValue(), num(urAlta).doubleValue(),
                num(cape).doubleValue(), num(dtSim).doubleValue())
            + " " + (astroAtivo() ? presetAstro.getSelectedItem() : "-")
            + String.format(Locale.ROOT, " %.3f %.4f",
                num(astroDt).doubleValue(), num(astroDfase).doubleValue())
            + String.format(Locale.ROOT, " %d %d %.4f %.4f %.4f %.4f %.4f %.4f %.0f %d %.0f",
                num(nSois).intValue(), num(nLuas).intValue(),
                num(ganhoGalaxia).doubleValue(), num(ganhoNebulosa).doubleValue(),
                num(ganhoEstrelas).doubleValue(), num(ganhoLuar).doubleValue(),
                num(exposicao).doubleValue(), num(corForte).doubleValue(),
                num(relogioVelocidade).doubleValue(),
                relogioPausado.isSelected() ? 1 : 0,
                num(passoTempo).doubleValue());
        if (previewBusy) {
            // pedido substituido: so o ultimo vale, sem tocar em
            // barra nem status, que era parte do piscar
            previewPending = pedido;
            return;
        }
        enviarPreview(pedido);
    }

    private void enviarPreview(String pedido) {
        previewBusy = true;
        stop.setEnabled(true);
        String camadaPedido = pedido.split(" ")[2];
        // mesma tarefa "preview" para o fluxo continuo de quadros:
        // iniciar de novo nao reinicia a barra, so cancela a
        // conclusao pendente do quadro anterior
        fluxoProgresso.iniciar(agoraMs(), "preview", "preview " + camadaPedido, true);
        aplicarProgresso();
        try {
            previewIn.write(pedido + "\n");
            previewIn.flush();
        } catch (IOException e) {
            previewBusy = false;
            fluxoProgresso.falhar(agoraMs(), "preview", "preview falhou");
            aplicarProgresso();
            append("erro no preview: " + e.getMessage());
        }
    }

    private void ensurePreviewServer() throws IOException {
        String mundo = worldFile.getText().trim();
        String chavePreview = mundo + "|nucleos=" + nucleos.getSelectedItem();
        if (previewProcess != null && previewProcess.isAlive() && chavePreview.equals(previewWorld)) return;
        if (previewProcess != null) previewProcess.destroy();
        List<String> comando = new ArrayList<>();
        comando.add(binary.getText().trim());
        comando.add("preview-server");
        if (!mundo.isEmpty()) {
            comando.add("--bin");
            comando.add(mundo);
        }
        comando.add("--seed");
        comando.add(String.valueOf(num(seed).longValue()));
        comando.add("--hora");
        comando.add(String.format(Locale.ROOT, "%.1f", hora.getValue() / 10.0));
        adicionarNucleos(comando);
        append("$ " + String.join(" ", comando) + "  (persistente)");
        Process proc = new ProcessBuilder(comando).redirectErrorStream(true).start();
        previewProcess = proc;
        previewWorld = chavePreview;
        previewIn = new OutputStreamWriter(proc.getOutputStream(), StandardCharsets.UTF_8);
        camadasValidas.clear();
        Thread leitor = new Thread(() -> {
            try (BufferedReader r = new BufferedReader(
                    new InputStreamReader(proc.getInputStream(), StandardCharsets.UTF_8))) {
                String linha;
                while ((linha = r.readLine()) != null) {
                    String l = linha;
                    if (l.startsWith("DONE ")) {
                        // DONE id camada ms hora_simulada tempo_simulado_s arquivo
                        String[] f = l.split(" ", 7);
                        SwingUtilities.invokeLater(() -> previewDone(f));
                    } else if (l.startsWith("ERR ")) {
                        SwingUtilities.invokeLater(() -> {
                            previewBusy = false;
                            fluxoProgresso.falhar(agoraMs(), "preview", "preview falhou");
                            aplicarProgresso();
                            append("erro no preview: " + l);
                            String pendente = previewPending;
                            previewPending = null;
                            if (pendente != null) enviarPreview(pendente);
                        });
                    } else if (l.startsWith("PROGRESS ")) {
                        filaProgresso("preview", l);
                    } else {
                        append(l);
                    }
                }
            } catch (IOException ignored) {
                // processo encerrado pelo Parar ou ao fechar
            }
        }, "eet-preview");
        leitor.setDaemon(true);
        leitor.start();
    }

    private void previewDone(String[] f) {
        previewBusy = false;
        camadasValidas.add(f[2]);
        refreshLayers();
        if (f[2].equals(String.valueOf(camada.getSelectedItem()))) mostrarCamada();
        // Hora simulada vem do servidor no DONE e anda pelo
        // relogio; o slider e so o salto manual. Servidor antigo
        // sem os campos cai na hora do slider.
        String horaSimulada = (hora.getValue() / 10.0) + "h";
        if (f.length > 5) {
            try {
                double h = Double.parseDouble(f[4]);
                int hh = (int) Math.floor(h);
                int mm = (int) Math.floor((h - hh) * 60);
                horaSimulada = String.format(Locale.ROOT, "%02d:%02d", hh, mm)
                    + " simulada, tempo simulado "
                    + String.format(Locale.ROOT, "%.0f", Double.parseDouble(f[5])) + " s";
            } catch (NumberFormatException ignored) {
            }
        }
        setStatus(" hora " + horaSimulada + ", camada " + camada.getSelectedItem());
        String pendente = previewPending;
        previewPending = null;
        if (pendente != null) {
            // fluxo continuo: a barra nao completa nem reinicia
            // entre quadros, segue na mesma tarefa
            enviarPreview(pendente);
        } else {
            // graca maior que o periodo do timer da agua: se o
            // proximo quadro chega, a conclusao cancela e nada
            // pisca; no silencio, completa e limpa
            fluxoProgresso.concluir(agoraMs(), "preview", "preview " + f[2] + " pronto", 450);
            aplicarProgresso();
            stop.setEnabled(rodando);
        }
    }

    private void refreshLayers() {
        if (pastaRender == null) return;
        // assinatura antes de mexer na tabela: DONE de animacao a
        // cada quadro nao reconstrói a tabela nem repinta a toa
        StringBuilder assinatura = new StringBuilder();
        java.util.List<Object[]> linhas = new ArrayList<>();
        for (String nome : CAMADAS) {
            Path f = pastaRender.resolve(nome + ".png");
            if (!Files.isRegularFile(f)) continue;
            try {
                long tamanho = Files.size(f);
                String data = Files.getLastModifiedTime(f).toString()
                    .replace('T', ' ').substring(0, 16);
                assinatura.append(nome).append(':').append(tamanho).append(':').append(data).append(';');
                linhas.add(new Object[] {nome, f.getFileName().toString(),
                    String.format(Locale.ROOT, "%.2f", tamanho / 1048576.0), data});
            } catch (IOException ignored) {
                // camada some da lista, o log do render já contou
            }
        }
        if (assinatura.toString().equals(layerSignature)) return;
        layerSignature = assinatura.toString();
        layerModel.setRowCount(0);
        for (Object[] linha : linhas) layerModel.addRow(linha);
    }

    private void mostrarCamada() {
        String atual = String.valueOf(camada.getSelectedItem());
        if (pastaRender == null || !camadasValidas.contains(atual)) {
            if (pastaRender != null || !worldFile.getText().trim().isEmpty()) pedirPreview(atual);
            return;
        }
        showImage(pastaRender.resolve(atual + ".png"));
    }

    private void showImage(Path arquivo) {
        // decode fora da EDT: PNG de grade cheia travava a janela
        Thread t = new Thread(() -> {
            try {
                BufferedImage img = ImageIO.read(arquivo.toFile());
                SwingUtilities.invokeLater(() -> {
                    if (img == null) {
                        status.setText(" não consegui ler " + arquivo);
                        return;
                    }
                    mapView.setImage(img);
                    mapWindowView.setImage(img);
                    mapSummary.setText(arquivo.getFileName() + " " + img.getWidth() + "x" + img.getHeight());
                });
            } catch (IOException e) {
                SwingUtilities.invokeLater(() -> {
                    status.setText(" não consegui ler " + arquivo);
                    append("erro lendo " + arquivo + ": " + e.getMessage());
                });
            }
        }, "eet-imagem");
        t.setDaemon(true);
        t.start();
    }

    private void openLayerFile() {
        JFileChooser fc = new JFileChooser(Path.of(".").toFile());
        fc.setFileFilter(new FileNameExtensionFilter("Imagem (.png)", "png"));
        if (fc.showOpenDialog(this) == JFileChooser.APPROVE_OPTION) {
            showImage(fc.getSelectedFile().toPath());
            append("imagem aberta: " + fc.getSelectedFile().getName());
        }
    }

    private void saveLayerCopy() {
        if (pastaRender == null) {
            append("renderize antes de salvar a camada");
            return;
        }
        Path origem = pastaRender.resolve(camada.getSelectedItem() + ".png");
        if (!Files.isRegularFile(origem)) {
            append("camada ainda não renderizada: " + origem.getFileName());
            return;
        }
        JFileChooser fc = new JFileChooser(Path.of(".").toFile());
        fc.setSelectedFile(new File(origem.getFileName().toString()));
        if (fc.showSaveDialog(this) == JFileChooser.APPROVE_OPTION) {
            try {
                Files.copy(origem, fc.getSelectedFile().toPath(), StandardCopyOption.REPLACE_EXISTING);
                append("camada salva em " + fc.getSelectedFile().getAbsolutePath());
            } catch (IOException e) {
                append("não consegui salvar: " + e.getMessage());
            }
        }
    }

    private void toggleMapWindow() {
        if (mapWindow == null) {
            mapWindow = new JFrame("EET: camada");
            mapWindow.setSize(760, 760);
            mapWindow.add(mapWindowView);
            mapWindow.setLocationRelativeTo(this);
            mapWindow.addWindowListener(new WindowAdapter() {
                @Override public void windowClosed(WindowEvent e) { mapWindow = null; }
            });
            mapWindow.setVisible(true);
        } else {
            mapWindow.dispose();
            mapWindow = null;
        }
    }

    // ================================================================ natureza
    private void loadSpecies() {
        if (speciesLoaded || !validateBinary()) return;
        speciesLoaded = true;
        runCaptureAsync(List.of(binary.getText().trim(), "species"), linhas -> {
            for (String line : linhas) {
                String[] f = line.split("\\|");
                if (f.length >= 2 && !f[1].equals("Animal")) plantSpecies.addItem(f[0]);
            }
            if (plantSpecies.getItemCount() == 0) {
                plantInfo.setText("motor não devolveu espécies");
            } else {
                regenPlant();
            }
        });
    }

    private void regenPlant() {
        Object sp = plantSpecies.getSelectedItem();
        if (sp == null || !validateBinary()) return;
        Path out = Path.of(System.getProperty("java.io.tmpdir"), "eet-plant-preview");
        List<String> cmd = List.of(binary.getText().trim(), "plant",
            "--species", sp.toString(), "--age", String.valueOf(plantAge.getValue()),
            "--seed", String.valueOf(num(seed).longValue()), "--out", out.toString());
        runCaptureAsync(cmd, linhas -> {
            String path = null;
            for (String line : linhas) {
                if (line.endsWith(".obj")) path = line.trim();
            }
            if (path == null) {
                plantInfo.setText("sem árvore para esse clima");
                return;
            }
            try {
                PlantMesh m = PlantMesh.read(Path.of(path));
                plantView.setMesh(m);
                plantInfo.setText(m.tris.size() + " triângulos, " + plantAge.getValue() + " anos");
            } catch (IOException e) {
                plantInfo.setText("erro: " + e.getMessage());
            }
        });
    }

    /** Captura curta do motor sem travar a interface. */
    private void runCaptureAsync(List<String> cmd, java.util.function.Consumer<List<String>> done) {
        Thread t = new Thread(() -> {
            List<String> out = new ArrayList<>();
            try {
                Process p = new ProcessBuilder(cmd).redirectErrorStream(true).start();
                try (BufferedReader r = new BufferedReader(
                        new InputStreamReader(p.getInputStream(), StandardCharsets.UTF_8))) {
                    String line;
                    while ((line = r.readLine()) != null) out.add(line);
                }
                p.waitFor(30, TimeUnit.SECONDS);
            } catch (IOException e) {
                SwingUtilities.invokeLater(() -> append("erro ao rodar o motor: " + e.getMessage()));
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
            SwingUtilities.invokeLater(() -> done.accept(out));
        }, "eet-captura");
        t.setDaemon(true);
        t.start();
    }

    // ================================================================ avançado
    private void loadTuning(boolean force) {
        if ((tuneLoaded && !force) || !validateBinary()) return;
        runCaptureAsync(List.of(binary.getText().trim(), "params"), linhas -> {
            List<String[]> specs = new ArrayList<>();
            for (String line : linhas) {
                String[] f = line.split("\\|", 4);
                if (f.length == 4) specs.add(f);
            }
            if (specs.isEmpty()) {
                append("o motor não devolveu parâmetros; pressione \"Recarregar do motor\".");
                return;
            }
            tuneModel.setRowCount(0);
            for (String[] f : specs) {
                tuneModel.addRow(new Object[] {f[0], f[1], tuning.getOrDefault(f[1], f[3]), f[3]});
            }
            tuneLoaded = true;
            append(specs.size() + " parâmetros do Enki carregados na aba Avançado");
        });
    }

    private void collectTuning() {
        if (!tuneLoaded) return;
        if (tuneTable.isEditing()) tuneTable.getCellEditor().stopCellEditing();
        for (int r = 0; r < tuneModel.getRowCount(); r++) {
            String key = String.valueOf(tuneModel.getValueAt(r, 1));
            String val = String.valueOf(tuneModel.getValueAt(r, 2)).trim();
            String def = String.valueOf(tuneModel.getValueAt(r, 3));
            if (val.isEmpty() || val.equals(def)) tuning.remove(key);
            else tuning.put(key, val);
        }
    }

    // ================================================================ ao vivo
    private void wireLive() {
        hora.addChangeListener(e -> {
            horaValor.setText((hora.getValue() / 10.0) + "h");
            camadasValidas.removeAll(List.of("iluminacao", "sombra", "agua", "ceu", "composto"));
            if (!hora.getValueIsAdjusting()) liveTimer.restart();
        });
        seed.addChangeListener(e -> {
            camadasValidas.clear();
            liveTimer.restart();
        });
        genero.addActionListener(e -> {
            camadasValidas.remove("ceu");
            liveTimer.restart();
        });
        presetTempo.addActionListener(e -> {
            camadasValidas.remove("ceu");
            liveTimer.restart();
        });
        presetAstro.addActionListener(e -> {
            camadasValidas.removeAll(List.of("iluminacao", "sombra", "agua", "ceu", "composto"));
            liveTimer.restart();
        });
        astroDt.addChangeListener(e -> {
            camadasValidas.removeAll(List.of("iluminacao", "sombra", "agua", "ceu", "composto"));
            liveTimer.restart();
        });
        astroDfase.addChangeListener(e -> {
            camadasValidas.removeAll(List.of("iluminacao", "sombra", "agua", "ceu", "composto"));
            liveTimer.restart();
        });
        // Relogio: mudar velocidade, pausa ou passo pede um quadro
        // ja, para o servidor aplicar a regra nova e o passo uma
        // unica vez por mudanca de valor.
        relogioVelocidade.addChangeListener(e -> {
            if (previewProcess != null && previewProcess.isAlive()) renderizar();
        });
        relogioPausado.addActionListener(e -> {
            if (previewProcess != null && previewProcess.isAlive()) renderizar();
        });
        passoTempo.addChangeListener(e -> {
            if (previewProcess != null && previewProcess.isAlive()) renderizar();
        });
        dtSim.addChangeListener(e -> {
            if (previewProcess != null && previewProcess.isAlive()) renderizar();
        });
        worldFile.getDocument().addDocumentListener(new DocumentListener() {
            private void apply() { camadasValidas.clear(); validateTimer.restart(); }
            @Override public void insertUpdate(DocumentEvent e) { apply(); }
            @Override public void removeUpdate(DocumentEvent e) { apply(); }
            @Override public void changedUpdate(DocumentEvent e) { apply(); }
        });
        cacheDir.getDocument().addDocumentListener(new DocumentListener() {
            private void apply() { refreshTimer.restart(); }
            @Override public void insertUpdate(DocumentEvent e) { apply(); }
            @Override public void removeUpdate(DocumentEvent e) { apply(); }
            @Override public void changedUpdate(DocumentEvent e) { apply(); }
        });
        JRootPane root = getRootPane();
        root.getInputMap(JComponent.WHEN_IN_FOCUSED_WINDOW)
            .put(KeyStroke.getKeyStroke(KeyEvent.VK_ENTER, KeyEvent.CTRL_DOWN_MASK), "jogar");
        root.getActionMap().put("jogar", new AbstractAction() {
            @Override public void actionPerformed(java.awt.event.ActionEvent e) { jogar3d(); }
        });
        root.getInputMap(JComponent.WHEN_IN_FOCUSED_WINDOW)
            .put(KeyStroke.getKeyStroke(KeyEvent.VK_R, KeyEvent.CTRL_DOWN_MASK), "render");
        root.getActionMap().put("render", new AbstractAction() {
            @Override public void actionPerformed(java.awt.event.ActionEvent e) { renderizar(); }
        });
        root.getInputMap(JComponent.WHEN_IN_FOCUSED_WINDOW)
            .put(KeyStroke.getKeyStroke(KeyEvent.VK_S, KeyEvent.CTRL_DOWN_MASK), "salvar");
        root.getActionMap().put("salvar", new AbstractAction() {
            @Override public void actionPerformed(java.awt.event.ActionEvent e) {
                collect();
                saveConfig();
                append("configurações salvas em eet.properties");
            }
        });
    }

    // ================================================================ util
    private static JSpinner spin(Number valor, Comparable<?> min, Comparable<?> max, Number passo, String formato) {
        JSpinner sp = new JSpinner(new SpinnerNumberModel(valor, min, max, passo));
        sp.setEditor(new JSpinner.NumberEditor(sp, formato));
        sp.setPreferredSize(new Dimension(120, 26));
        // valor digitado não confirmado é commitado ao sair do campo
        ((JSpinner.DefaultEditor) sp.getEditor()).getTextField()
            .setFocusLostBehavior(JFormattedTextField.COMMIT_OR_REVERT);
        return sp;
    }

    private static Number num(JSpinner sp) {
        try {
            sp.commitEdit();
        } catch (java.text.ParseException ignored) {
            // mantém o último valor válido, como no Enki
        }
        return (Number) sp.getValue();
    }

    private int section(JPanel p, String titulo, int y) {
        JLabel l = new JLabel(titulo.toUpperCase(Locale.ROOT));
        l.setFont(l.getFont().deriveFont(Font.BOLD));
        l.setForeground(new Color(0x2E, 0x5A, 0x88));
        l.setBorder(new EmptyBorder(10, 0, 4, 0));
        GridBagConstraints c = new GridBagConstraints();
        c.gridx = 0;
        c.gridy = y;
        c.gridwidth = 2;
        c.anchor = GridBagConstraints.WEST;
        c.fill = GridBagConstraints.HORIZONTAL;
        p.add(l, c);
        return y + 1;
    }

    private int row(JPanel p, String rotulo, Component campo, int y) {
        GridBagConstraints a = new GridBagConstraints();
        a.gridx = 0;
        a.gridy = y;
        a.anchor = GridBagConstraints.WEST;
        a.insets = new Insets(2, 0, 2, 8);
        p.add(new JLabel(rotulo), a);
        GridBagConstraints b = new GridBagConstraints();
        b.gridx = 1;
        b.gridy = y;
        b.weightx = 1;
        b.fill = GridBagConstraints.HORIZONTAL;
        b.insets = new Insets(2, 0, 2, 0);
        p.add(campo, b);
        return y + 1;
    }

    /** Arrastar .bin ou .png para a janela, vários de uma vez, como no Enki. */
    private void dropFiles(JComponent alvo) {
        alvo.setTransferHandler(new TransferHandler() {
            @Override public boolean canImport(TransferSupport s) {
                return s.isDataFlavorSupported(DataFlavor.javaFileListFlavor);
            }

            @Override
            @SuppressWarnings("unchecked")
            public boolean importData(TransferSupport s) {
                try {
                    List<File> arquivos = (List<File>) s.getTransferable()
                        .getTransferData(DataFlavor.javaFileListFlavor);
                    boolean usou = false;
                    for (File f : arquivos) {
                        String nome = f.getName().toLowerCase(Locale.ROOT);
                        if (nome.endsWith(".bin")) {
                            worldFile.setText(f.getAbsolutePath());
                            append("mundo escolhido: " + f.getName());
                            validateWorld();
                            usou = true;
                        } else if (nome.endsWith(".png")) {
                            showImage(f.toPath());
                            append("imagem aberta: " + f.getName());
                            usou = true;
                        } else {
                            append("formato não reconhecido: " + f.getName());
                        }
                    }
                    if (usou && !worldFile.getText().trim().isEmpty()) renderizar();
                    return usou;
                } catch (Exception e) {
                    append("erro ao soltar arquivo: " + e.getMessage());
                    return false;
                }
            }
        });
    }

    /** Painel de imagem com escala proporcional e zoom, como o MapView do Enki. */
    private static final class ImageView extends JPanel {
        private BufferedImage img;
        private BufferedImage scaled;
        private int scaledW = -1;
        private int scaledH = -1;
        private double zoom; // 0 = ajustar à janela

        ImageView() {
            setBackground(new Color(28, 30, 34));
            addMouseWheelListener(e -> {
                if (img == null) return;
                double base = zoom == 0 ? fitScale() : zoom;
                zoom = Math.max(0.05, Math.min(8.0, base * Math.pow(1.1, -e.getWheelRotation())));
                repaint();
            });
        }

        void setImage(BufferedImage i) {
            img = i;
            scaled = null;
            repaint();
        }

        void setZoom(double z) {
            zoom = z;
            repaint();
        }

        private double fitScale() {
            if (img == null) return 1.0;
            return Math.min(getWidth() / (double) img.getWidth(), getHeight() / (double) img.getHeight());
        }

        @Override protected void paintComponent(Graphics g0) {
            super.paintComponent(g0);
            Graphics2D g = (Graphics2D) g0;
            if (img == null) {
                g.setColor(Color.LIGHT_GRAY);
                String t = "escolha um mundo na aba Mundos e renderize, ou Jogar 3D";
                g.drawString(t, Math.max(8, (getWidth() - g.getFontMetrics().stringWidth(t)) / 2),
                    getHeight() / 2);
                return;
            }
            g.setRenderingHint(RenderingHints.KEY_INTERPOLATION,
                RenderingHints.VALUE_INTERPOLATION_BILINEAR);
            double k = zoom == 0 ? fitScale() : zoom;
            int w = Math.max(1, (int) Math.round(img.getWidth() * k));
            int h = Math.max(1, (int) Math.round(img.getHeight() * k));
            // escala uma vez por tamanho, nao a cada repaint e zoom
            if (scaled == null || scaledW != w || scaledH != h) {
                scaled = new BufferedImage(w, h, BufferedImage.TYPE_INT_RGB);
                Graphics2D sg = scaled.createGraphics();
                sg.setRenderingHint(RenderingHints.KEY_INTERPOLATION,
                    RenderingHints.VALUE_INTERPOLATION_BILINEAR);
                sg.drawImage(img, 0, 0, w, h, null);
                sg.dispose();
                scaledW = w;
                scaledH = h;
            }
            g.drawImage(scaled, (getWidth() - w) / 2, (getHeight() - h) / 2, null);
        }
    }

    /** Malha lida do OBJ da planta: triângulos com material, como no Enki. */
    private static final class PlantMesh {
        final List<float[]> tris = new ArrayList<>();
        double maxR = 1e-3;
        double maxY = 1e-3;

        static PlantMesh read(Path f) throws IOException {
            PlantMesh m = new PlantMesh();
            List<float[]> vs = new ArrayList<>();
            List<int[]> fs = new ArrayList<>();
            List<Integer> mats = new ArrayList<>();
            int mat = 1;
            for (String line : Files.readAllLines(f)) {
                if (line.startsWith("v ")) {
                    String[] t = line.trim().split("\\s+");
                    vs.add(new float[] {Float.parseFloat(t[1]), Float.parseFloat(t[2]), Float.parseFloat(t[3])});
                } else if (line.startsWith("usemtl")) {
                    mat = line.trim().split("\\s+")[1].equals("leaf") ? 1 : 0;
                } else if (line.startsWith("f ")) {
                    String[] t = line.trim().split("\\s+");
                    int[] idx = new int[t.length - 1];
                    for (int i = 1; i < t.length; i++) {
                        idx[i - 1] = Integer.parseInt(t[i].split("/")[0]) - 1;
                    }
                    fs.add(idx);
                    mats.add(mat);
                }
            }
            for (int fi = 0; fi < fs.size(); fi++) {
                int[] idx = fs.get(fi);
                float mt = mats.get(fi);
                for (int k = 1; k + 1 < idx.length; k++) {
                    float[] a = vs.get(idx[0]);
                    float[] b = vs.get(idx[k]);
                    float[] c = vs.get(idx[k + 1]);
                    m.tris.add(new float[] {a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2], mt});
                }
            }
            for (float[] t : m.tris) {
                for (int k = 0; k < 3; k++) {
                    m.maxR = Math.max(m.maxR, Math.hypot(t[k * 3], t[k * 3 + 2]));
                    m.maxY = Math.max(m.maxY, t[k * 3 + 1]);
                }
            }
            return m;
        }
    }

    /** Planta girando em torno de Y, pintor por profundidade, como no Enki. */
    private static final class PlantView extends JPanel {
        private PlantMesh mesh;
        private double ang;
        private long lastPaintNanos;
        private int tick;

        PlantView() {
            setBackground(new Color(28, 30, 34));
        }

        void setMesh(PlantMesh m) {
            mesh = m;
            repaint();
        }

        void spin() {
            if (mesh == null || !isShowing()) return;
            tick++;
            if (lastPaintNanos > 30_000_000L && (tick & 1) != 0) return;
            ang += 0.03;
            repaint();
        }

        @Override protected void paintComponent(Graphics g0) {
            super.paintComponent(g0);
            if (mesh == null || mesh.tris.isEmpty()) return;
            long t0 = System.nanoTime();
            Graphics2D g = (Graphics2D) g0;
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            double ca = Math.cos(ang);
            double sa = Math.sin(ang);
            double scale = Math.min(getWidth() * 0.42 / mesh.maxR, getHeight() * 0.82 / mesh.maxY);
            double cx = getWidth() / 2.0;
            double cy = getHeight() * 0.94;
            int n = mesh.tris.size();
            float[][] proj = new float[n][7];
            float dmin = Float.MAX_VALUE;
            float dmax = -Float.MAX_VALUE;
            for (int i = 0; i < n; i++) {
                float[] t = mesh.tris.get(i);
                float depth = 0;
                for (int k = 0; k < 3; k++) {
                    double x = t[k * 3];
                    double y = t[k * 3 + 1];
                    double z = t[k * 3 + 2];
                    double rx = x * ca - z * sa;
                    double rz = x * sa + z * ca;
                    proj[i][k * 2] = (float) (cx + rx * scale);
                    proj[i][k * 2 + 1] = (float) (cy - y * scale);
                    depth += (float) rz;
                }
                proj[i][6] = depth / 3f;
                dmin = Math.min(dmin, proj[i][6]);
                dmax = Math.max(dmax, proj[i][6]);
            }
            Integer[] order = new Integer[n];
            Arrays.setAll(order, i -> i);
            Arrays.sort(order, Comparator.comparingDouble(i -> -proj[i][6]));
            float span = Math.max(1e-3f, dmax - dmin);
            int[] px = new int[3];
            int[] py = new int[3];
            for (int i : order) {
                double k = 1.0 - (proj[i][6] - dmin) / span;
                int v = (int) (60 + 160 * k);
                boolean leaf = mesh.tris.get(i)[9] == 1;
                g.setColor(leaf
                    ? new Color(v, Math.min(255, (int) (v * 1.1) + 20), (int) (v * 0.8))
                    : new Color((int) (80 + 100 * k), (int) (55 + 60 * k), (int) (35 + 30 * k)));
                for (int vtx = 0; vtx < 3; vtx++) {
                    px[vtx] = (int) proj[i][vtx * 2];
                    py[vtx] = (int) proj[i][vtx * 2 + 1];
                }
                g.fillPolygon(px, py, 3);
            }
            lastPaintNanos = System.nanoTime() - t0;
        }
    }

    /** Sequencia simulada do bug: timer de 180 ms pedindo preview
     *  composto, DONE em 20 a 80 ms, pedido substituido no meio.
     *  No desenho antigo cada ciclo alternava indeterminada, 100 e
     *  texto novo. Aqui a barra pinta uma vez, segue estavel no
     *  fluxo continuo e so completa depois do silencio. */
    private static int testeProgresso() {
        FluxoProgresso fluxo = new FluxoProgresso();
        java.util.List<String> log = new java.util.ArrayList<>();
        java.util.function.LongConsumer tick = t -> {
            FluxoProgresso.Estado e = fluxo.tick(t);
            if (e != null) log.add("t=" + t + " visivel=" + e.visivel()
                + " valor=" + e.valor() + " indet=" + e.indeterminado()
                + " texto=\"" + e.texto() + "\"");
        };
        // fluxo continuo: 10 quadros, pedido a cada 180 ms
        for (int i = 0; i < 10; i++) {
            long t = i * 180L;
            fluxo.iniciar(t, "preview", "preview composto", true);
            tick.accept(t);
            fluxo.concluir(t + 60, "preview", "preview composto pronto", 450);
            tick.accept(t + 60);
            tick.accept(t + 120);
        }
        int pinturasFluxo = fluxo.pinturas;
        // silencio: completa apos a graca e limpa depois
        for (long t = 1800; t <= 3400; t += 100) tick.accept(t);
        // motor: fracoes fora de ordem e rajada de 1000 linhas
        fluxo.iniciar(4000, "motor", "render", true);
        tick.accept(4000);
        for (int i = 0; i < 1000; i++) {
            fluxo.atualizar(4000 + i / 12, "motor", (i % 97) / 100.0, "etapa");
        }
        fluxo.atualizar(4090, "motor", 0.42, "etapa");
        tick.accept(4050);
        tick.accept(4100);
        fluxo.atualizar(4110, "motor", 0.30, "etapa");
        tick.accept(4200);
        fluxo.concluir(4300, "motor", "render pronto", 0);
        tick.accept(4300);
        tick.accept(5200);
        log.forEach(System.out::println);
        boolean ok = pinturasFluxo == 1
            && log.stream().filter(l -> l.contains("valor=100")).count() == 2
            && log.stream().noneMatch(l -> l.contains("valor=30"))
            && fluxo.pinturas <= 8;
        System.out.println("teste-progresso: pinturas no fluxo continuo=" + pinturasFluxo
            + " pinturas totais=" + fluxo.pinturas
            + " (desenho antigo: 2 alternancias por quadro, 20 em 10 quadros)");
        System.out.println(ok ? "teste-progresso: tudo passou" : "teste-progresso: FALHOU");
        return ok ? 0 : 1;
    }

    public static void main(String[] args) throws Exception {
        if (args.length >= 2 && args[0].equals("--interface-png")) {
            int w = args.length >= 4 ? Integer.parseInt(args[2]) : 1280;
            int h = args.length >= 4 ? Integer.parseInt(args[3]) : 840;
            try { UIManager.setLookAndFeel(UIManager.getSystemLookAndFeelClassName()); } catch (Exception ignored) {}
            SwingUtilities.invokeAndWait(() -> {
                Eet f = new Eet(Path.of("../target/release/eet"), null, null, null);
                f.setSize(w, h); f.setVisible(true); f.validate(); f.getContentPane().doLayout();
                try { Thread.sleep(300); } catch (InterruptedException ignored) {}
                BufferedImage img = new BufferedImage(w, h, BufferedImage.TYPE_INT_ARGB);
                Graphics2D g = img.createGraphics(); f.getContentPane().paintAll(g); g.dispose();
                try { ImageIO.write(img, "png", Path.of(args[1]).toFile()); }
                catch (IOException e) { throw new RuntimeException(e); }
                f.dispose();
            });
            System.exit(0);
        }
        for (String arg : args) {
            if (arg.equals("--teste-progresso")) {
                System.exit(testeProgresso());
            }
        }
        boolean headless = GraphicsEnvironment.isHeadless();
        Path binario = Path.of("../target/release/eet");
        Path mundoBin = null;
        Path cache = null;
        Path cidadeMarduk = null;
        for (int i = 0; i < args.length; i++) {
            String arg = args[i];
            if (arg.equals("--headless")) {
                headless = true;
            } else if (arg.equals("--marduk") || arg.equals("--cidade")) {
                // Cidade do Marduk: preenche o campo da interface.
                // Sem isto o caminho da cidade caia no ramo final
                // e sobrescrevia o binario do eet.
                if (i + 1 < args.length) cidadeMarduk = Path.of(args[++i]);
            } else if (arg.equals("--listar-mundos")) {
                Path pasta = Path.of(args[++i]);
                List<Path> mundos = listarMundos(pasta, "");
                for (Path f : mundos) {
                    System.out.println(f.getFileName() + " " + Files.size(f) + " bytes");
                }
                System.out.println("EET listar-mundos: " + mundos.size() + " mundo(s) em " + pasta);
                return;
            } else if (arg.equals("--cache")) {
                cache = Path.of(args[++i]);
            } else if (arg.endsWith(".bin")) {
                mundoBin = Path.of(arg);
            } else {
                binario = Path.of(arg);
            }
        }
        if (headless) {
            Path pastaRender = Files.createTempDirectory("eet-render");
            List<String> comando = new ArrayList<>(List.of(binario.toString(), "render"));
            if (mundoBin != null) {
                comando.add("--bin");
                comando.add(mundoBin.toString());
            }
            comando.addAll(List.of("--seed", "7", "--hora", "10.5", "--camada", "composto", "--lado", "384", "--out", pastaRender.toString()));
            Process processo = new ProcessBuilder(comando).redirectErrorStream(true).start();
            System.out.print(new String(processo.getInputStream().readAllBytes(), StandardCharsets.UTF_8));
            if (processo.waitFor() != 0) System.exit(1);
            int conferidas = 0;
            for (String nome : new String[] {"composto"}) {
                File arquivo = pastaRender.resolve(nome + ".png").toFile();
                BufferedImage lida = ImageIO.read(arquivo);
                if (lida == null) {
                    System.err.println("camada não lida: " + nome);
                    System.exit(1);
                }
                System.out.println(nome + " " + lida.getWidth() + "x" + lida.getHeight());
                conferidas++;
            }
            System.out.println("EET headless: " + conferidas + " camada de preview conferida");
            return;
        }
        try {
            UIManager.setLookAndFeel(UIManager.getSystemLookAndFeelClassName());
        } catch (Exception ignored) {
            // segue com o visual padrão
        }
        Path b = binario;
        Path m = mundoBin;
        Path c = cache;
        Path cidade = cidadeMarduk;
        SwingUtilities.invokeLater(() -> new Eet(b, m, c, cidade).setVisible(true));
    }
}
