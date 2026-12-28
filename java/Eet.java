import javax.imageio.ImageIO;
import javax.swing.*;
import javax.swing.border.EmptyBorder;
import javax.swing.event.DocumentEvent;
import javax.swing.event.DocumentListener;
import javax.swing.filechooser.FileNameExtensionFilter;
import java.awt.*;
import java.awt.datatransfer.DataFlavor;
import java.awt.event.MouseAdapter;
import java.awt.event.MouseEvent;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import java.util.regex.Pattern;
import java.util.stream.Stream;

/**
 * Enuma Elish Tests (EET): servidor e cliente juntos, mundo do Enki com
 * shaders da Ishtar e arvores, numa interface so.
 *
 * Swing puro (sem dependencias), Java 17+, no mesmo padrao do launcher do
 * Enki: configuracoes a esquerda, abas Mapa e Mundos a direita, console
 * embaixo, paineis divisiveis e arrastar .bin para dentro da janela.
 * A aba Mundos lista os world_*.bin da pasta do cache igual a do Enki,
 * sem gerenciador externo: Atualizar, Usar selecionado, duplo clique usa.
 *
 *   javac -d out Eet.java
 *   java -cp out Eet [binario-eet] [mundo.bin] [--cache pasta]
 *   java -cp out Eet --headless [binario-eet] mundo.bin
 *   java -cp out Eet --listar-mundos pasta-do-cache
 */
public final class Eet extends JFrame {
    private static final String[] CAMADAS = {
        "composto", "tipo", "iluminacao", "agua", "arvores", "ceu"
    };

    // ---- configuracoes (painel da esquerda, como no Enki) ----
    private final JTextField binary;
    private final JTextField worldFile = new JTextField(46);
    private final JTextField cacheDir = new JTextField("cache", 30);
    private final JSpinner seed = new JSpinner(new SpinnerNumberModel(7L, 0L, 4_294_967_295L, 1L));
    private final JSlider hora = new JSlider(0, 240, 105);
    private final JLabel horaValor = new JLabel("10.5h");
    private final JComboBox<String> camada = new JComboBox<>(CAMADAS);

    // ---- acoes / saida ----
    private final JButton render = new JButton("Renderizar no servidor");
    private final JButton refresh = new JButton("Atualizar");
    private final JTextArea log = new JTextArea(10, 80);
    private final JLabel status = new JLabel(" pronto");

    // ---- mapa / mundos ----
    private final DefaultListModel<Path> worlds = new DefaultListModel<>();
    private final JList<Path> worldList = new JList<>(worlds);
    private final JTextField worldFilter = new JTextField();
    private final JLabel imagem = new JLabel("escolha um mundo na aba Mundos e renderize", JLabel.CENTER);
    private Path pastaRender;
    private BufferedImage atual;

    private Eet(Path binario, Path mundoBin, Path cache) {
        super("Enuma Elish Tests (EET)");
        binary = new JTextField(binario.toString(), 46);
        if (mundoBin != null) worldFile.setText(mundoBin.toAbsolutePath().toString());
        if (cache != null) cacheDir.setText(cache.toString());
        setDefaultCloseOperation(EXIT_ON_CLOSE);
        log.setEditable(false);
        log.setFont(new Font(Font.MONOSPACED, Font.PLAIN, 12));
        hora.addChangeListener(e -> horaValor.setText((hora.getValue() / 10.0) + "h"));

        JTabbedPane tabs = new JTabbedPane();
        tabs.addTab("Mapa", mapTab());
        tabs.addTab("Mundos", worldsTab());

        JSplitPane lower = new JSplitPane(JSplitPane.VERTICAL_SPLIT, tabs, consolePanel());
        lower.setResizeWeight(0.68);
        lower.setDividerLocation(460);
        JSplitPane main = new JSplitPane(JSplitPane.HORIZONTAL_SPLIT, settingsScroll(), lower);
        main.setResizeWeight(0.30);
        main.setDividerLocation(430);

        setLayout(new BorderLayout());
        add(toolbar(), BorderLayout.NORTH);
        add(main, BorderLayout.CENTER);
        add(statusBar(), BorderLayout.SOUTH);
        dropFiles(getRootPane());
        refreshWorlds();
        Dimension scr = Toolkit.getDefaultToolkit().getScreenSize();
        setSize(Math.max(900, Math.min(1280, scr.width)), Math.max(600, Math.min(840, scr.height)));
        setLocationRelativeTo(null);
    }

    // ================================================================ barras
    private JToolBar toolbar() {
        render.addActionListener(e -> renderizar());
        render.setToolTipText("Servidor calcula as camadas com a Ishtar, cliente mostra pronto");
        refresh.setToolTipText("Relistar os world_*.bin da pasta do cache");
        refresh.addActionListener(e -> refreshWorlds());
        JToolBar tb = new JToolBar();
        tb.setFloatable(false);
        tb.setBorder(new EmptyBorder(6, 8, 6, 8));
        tb.add(render);
        tb.addSeparator(new Dimension(8, 0));
        tb.add(refresh);
        return tb;
    }

    private JPanel statusBar() {
        JPanel p = new JPanel(new BorderLayout(8, 0));
        p.setBorder(new EmptyBorder(2, 8, 2, 8));
        p.add(status, BorderLayout.WEST);
        return p;
    }

    private JPanel consolePanel() {
        JButton clear = new JButton("Limpar");
        clear.addActionListener(e -> log.setText(""));
        JPanel bar = new JPanel(new FlowLayout(FlowLayout.LEFT, 6, 2));
        bar.add(new JLabel("Saida do servidor"));
        bar.add(Box.createHorizontalStrut(8));
        bar.add(clear);
        JPanel p = new JPanel(new BorderLayout());
        p.add(bar, BorderLayout.NORTH);
        p.add(new JScrollPane(log), BorderLayout.CENTER);
        return p;
    }

    private void append(String linha) {
        log.append(linha + "\n");
        log.setCaretPosition(log.getDocument().getLength());
    }

    // ================================================================ paineis
    private JScrollPane settingsScroll() {
        JPanel p = new JPanel(new GridBagLayout());
        p.setBorder(new EmptyBorder(8, 8, 8, 8));
        int y = 0;
        y = section(p, "Mundo", y);
        y = row(p, "Arquivo .bin (vazio = fixture)", worldFileRow(), y);
        y = row(p, "Pasta do cache", cacheDir, y);
        y = section(p, "Shader (Ishtar, no servidor)", y);
        y = row(p, "Seed", seed, y);
        JPanel horaRow = new JPanel(new BorderLayout(6, 0));
        horaRow.add(hora, BorderLayout.CENTER);
        horaRow.add(horaValor, BorderLayout.EAST);
        y = row(p, "Hora do sol", horaRow, y);
        y = row(p, "Camada", camada, y);
        y = section(p, "Motor", y);
        y = row(p, "Executavel eet", binary, y);
        GridBagConstraints c = new GridBagConstraints();
        c.gridx = 0;
        c.gridy = y;
        c.weighty = 1;
        p.add(Box.createVerticalGlue(), c);
        JScrollPane sc = new JScrollPane(p);
        sc.setBorder(BorderFactory.createTitledBorder("Configuracoes"));
        sc.getVerticalScrollBar().setUnitIncrement(18);
        return sc;
    }

    private JPanel worldFileRow() {
        JButton pick = new JButton("Escolher...");
        pick.setToolTipText("Escolher o .bin do mundo a mao, comecando na pasta do cache");
        pick.addActionListener(e -> {
            Path start = Files.isDirectory(cachePath()) ? cachePath() : Path.of(".");
            JFileChooser fc = new JFileChooser(start.toFile());
            fc.setFileFilter(new FileNameExtensionFilter("Mundo (.bin)", "bin"));
            if (fc.showOpenDialog(this) == JFileChooser.APPROVE_OPTION) {
                worldFile.setText(fc.getSelectedFile().getAbsolutePath());
                append("mundo escolhido: " + fc.getSelectedFile().getName());
            }
        });
        JPanel p = new JPanel(new BorderLayout(6, 0));
        p.add(worldFile, BorderLayout.CENTER);
        p.add(pick, BorderLayout.EAST);
        return p;
    }

    private JPanel mapTab() {
        camada.addActionListener(e -> mostrarCamada());
        JPanel bar = new JPanel(new FlowLayout(FlowLayout.LEFT, 6, 2));
        bar.add(new JLabel("Filtrar mundos:"));
        worldFilter.setColumns(12);
        bar.add(worldFilter);
        JLabel hint = new JLabel("  (arraste um .bin para ca; duplo clique na aba Mundos usa o mundo)");
        hint.setForeground(Color.GRAY);
        bar.add(hint);
        JPanel p = new JPanel(new BorderLayout());
        p.add(bar, BorderLayout.NORTH);
        p.add(new JScrollPane(imagem), BorderLayout.CENTER);
        return p;
    }

    private JPanel worldsTab() {
        worldList.setCellRenderer(new DefaultListCellRenderer() {
            @Override
            public Component getListCellRendererComponent(JList<?> l, Object v, int i, boolean sel, boolean foc) {
                super.getListCellRendererComponent(l, v, i, sel, foc);
                Path f = (Path) v;
                try {
                    long mb = Files.size(f) / (1024 * 1024);
                    setText(f.getFileName() + "   ·   " + mb + " MB   ·   "
                        + Files.getLastModifiedTime(f).toString().replace('T', ' ').substring(0, 16));
                } catch (IOException e) {
                    setText(f.getFileName().toString());
                }
                return this;
            }
        });
        JButton atualizar = new JButton("Atualizar");
        JButton use = new JButton("Usar selecionado");
        atualizar.addActionListener(e -> refreshWorlds());
        use.addActionListener(e -> useSelectedWorld());
        worldList.addMouseListener(new MouseAdapter() {
            @Override
            public void mouseClicked(MouseEvent e) {
                if (e.getClickCount() == 2) useSelectedWorld(); // duplo clique = usar
            }
        });
        worldFilter.getDocument().addDocumentListener(new DocumentListener() {
            private void apply() { refreshWorlds(); }
            @Override public void insertUpdate(DocumentEvent e) { apply(); }
            @Override public void removeUpdate(DocumentEvent e) { apply(); }
            @Override public void changedUpdate(DocumentEvent e) { apply(); }
        });
        JPanel bar = new JPanel(new FlowLayout(FlowLayout.LEFT, 8, 6));
        bar.add(atualizar);
        bar.add(use);
        JLabel hint = new JLabel("world_*.bin da pasta do cache, igual a aba Mundos do Enki");
        hint.setForeground(Color.GRAY);
        bar.add(hint);
        JPanel p = new JPanel(new BorderLayout());
        p.add(new JScrollPane(worldList), BorderLayout.CENTER);
        p.add(bar, BorderLayout.SOUTH);
        return p;
    }

    // ================================================================ mundos
    private Path cachePath() {
        String t = cacheDir.getText().trim();
        return Path.of(t.isEmpty() ? "cache" : t);
    }

    /** lista os world_*.bin do cache, como o refreshWorlds do Enki, com filtro */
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
            // pasta ainda nao existe: nenhum mundo salvo
        }
        return out;
    }

    private void refreshWorlds() {
        worlds.clear();
        listarMundos(cachePath(), worldFilter.getText()).forEach(worlds::addElement);
        status.setText(" " + worlds.size() + " mundo(s) em " + cachePath());
    }

    private void useSelectedWorld() {
        Path f = worldList.getSelectedValue();
        if (f == null) return;
        worldFile.setText(f.toAbsolutePath().toString());
        append("mundo escolhido: " + f.getFileName() + " (Configuracoes > Arquivo .bin)");
        renderizar();
    }

    // ================================================================ render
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
        comando.add(String.valueOf(((Number) seed.getValue()).longValue()));
        comando.add("--hora");
        comando.add(String.valueOf(hora.getValue() / 10.0));
        comando.add("--out");
        comando.add(saida.toString());
        return comando;
    }

    private void renderizar() {
        try {
            pastaRender = Files.createTempDirectory("eet-render");
            status.setText(" servidor calculando camadas...");
            Process processo = new ProcessBuilder(comandoRender(pastaRender))
                .redirectErrorStream(true)
                .start();
            String saida = new String(processo.getInputStream().readAllBytes());
            int codigo = processo.waitFor();
            saida.lines().forEach(this::append);
            if (codigo != 0) {
                status.setText(" render falhou, veja a saida do servidor");
                return;
            }
            mostrarCamada();
            status.setText(" hora " + (hora.getValue() / 10.0) + "h, camada " + camada.getSelectedItem());
        } catch (IOException | InterruptedException e) {
            status.setText(" erro: " + e.getMessage());
            append("erro: " + e.getMessage());
        }
    }

    private void mostrarCamada() {
        if (pastaRender == null) return;
        File arquivo = pastaRender.resolve(camada.getSelectedItem() + ".png").toFile();
        try {
            atual = ImageIO.read(arquivo);
        } catch (IOException e) {
            status.setText(" nao consegui ler " + arquivo.getPath());
            return;
        }
        if (atual == null) {
            status.setText(" nao consegui ler " + arquivo.getPath());
            return;
        }
        int max = 900;
        double k = Math.min(1.0, max / (double) Math.max(atual.getWidth(), atual.getHeight()));
        Image escalada = k < 1.0
            ? atual.getScaledInstance((int) (atual.getWidth() * k), (int) (atual.getHeight() * k), Image.SCALE_SMOOTH)
            : atual;
        imagem.setIcon(new ImageIcon(escalada));
        imagem.setText(null);
    }

    // ================================================================ util
    private int section(JPanel p, String titulo, int y) {
        JLabel l = new JLabel(titulo);
        l.setFont(l.getFont().deriveFont(Font.BOLD));
        l.setBorder(new EmptyBorder(10, 0, 4, 0));
        GridBagConstraints c = new GridBagConstraints();
        c.gridx = 0;
        c.gridy = y;
        c.gridwidth = 2;
        c.anchor = GridBagConstraints.WEST;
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

    /** arrastar e soltar .bin na janela vira mundo escolhido, como no Enki */
    private void dropFiles(JComponent alvo) {
        alvo.setTransferHandler(new TransferHandler() {
            @Override
            public boolean canImport(TransferSupport s) {
                return s.isDataFlavorSupported(DataFlavor.javaFileListFlavor);
            }

            @Override
            @SuppressWarnings("unchecked")
            public boolean importData(TransferSupport s) {
                try {
                    List<File> arquivos = (List<File>) s.getTransferable()
                        .getTransferData(DataFlavor.javaFileListFlavor);
                    for (File f : arquivos) {
                        if (f.getName().toLowerCase(Locale.ROOT).endsWith(".bin")) {
                            worldFile.setText(f.getAbsolutePath());
                            append("mundo escolhido: " + f.getName());
                            renderizar();
                            return true;
                        }
                    }
                } catch (Exception e) {
                    append("erro ao soltar arquivo: " + e.getMessage());
                }
                return false;
            }
        });
    }

    public static void main(String[] args) throws Exception {
        boolean headless = GraphicsEnvironment.isHeadless();
        Path binario = Path.of("../target/release/eet");
        Path mundoBin = null;
        Path cache = null;
        for (int i = 0; i < args.length; i++) {
            String arg = args[i];
            if (arg.equals("--headless")) {
                headless = true;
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
            comando.addAll(List.of("--seed", "7", "--hora", "10.5", "--out", pastaRender.toString()));
            Process processo = new ProcessBuilder(comando).redirectErrorStream(true).start();
            System.out.print(new String(processo.getInputStream().readAllBytes()));
            if (processo.waitFor() != 0) System.exit(1);
            int conferidas = 0;
            for (String nome : CAMADAS) {
                File arquivo = pastaRender.resolve(nome + ".png").toFile();
                BufferedImage lida = ImageIO.read(arquivo);
                if (lida == null) {
                    System.err.println("camada nao lida: " + nome);
                    System.exit(1);
                }
                System.out.println(nome + " " + lida.getWidth() + "x" + lida.getHeight());
                conferidas++;
            }
            System.out.println("EET headless: " + conferidas + " camadas conferidas");
            return;
        }
        Path b = binario;
        Path m = mundoBin;
        Path c = cache;
        SwingUtilities.invokeLater(() -> new Eet(b, m, c).setVisible(true));
    }
}
