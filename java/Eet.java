import java.awt.BorderLayout;
import java.awt.GraphicsEnvironment;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import javax.imageio.ImageIO;
import javax.swing.ImageIcon;
import javax.swing.JButton;
import javax.swing.JComboBox;
import javax.swing.JFileChooser;
import javax.swing.JFrame;
import javax.swing.JLabel;
import javax.swing.JPanel;
import javax.swing.JScrollPane;
import javax.swing.JSlider;
import javax.swing.JTextField;
import javax.swing.SwingUtilities;

/**
 * Enuma Elish Tests (EET), interface unica de teste.
 *
 * Swing, sem dependencias, Java 17 ou maior, no padrao dos launchers
 * do Enki e do Temenanki. A janela junta servidor e cliente: os
 * controles pedem render ao binario Rust `eet`, que carrega o `.bin`
 * do Enki, calcula as camadas com os shaders da Ishtar no servidor
 * embutido e devolve PNG por camada para o cliente mostrar.
 *
 * Uso: java -cp out Eet [caminho-do-binario-eet] [mundo.bin]
 * Com --headless, renderiza e confere as camadas sem abrir janela.
 */
public class Eet {
    private static final String[] CAMADAS = {
        "composto", "tipo", "iluminacao", "agua", "arvores", "ceu"
    };

    private final Path binario;
    private Path mundoBin;
    private Path pastaRender;
    private final JLabel imagem = new JLabel("renderize para ver o mundo", JLabel.CENTER);
    private final JLabel estado = new JLabel("pronto");
    private final JTextField semente = new JTextField("7", 6);
    private final JSlider hora = new JSlider(0, 240, 105);
    private final JComboBox<String> camada = new JComboBox<>(CAMADAS);

    private Eet(Path binario, Path mundoBin) {
        this.binario = binario;
        this.mundoBin = mundoBin;
    }

    private List<String> comandoRender(Path saida) {
        List<String> comando = new ArrayList<>();
        comando.add(binario.toString());
        comando.add("render");
        if (mundoBin != null) {
            comando.add("--bin");
            comando.add(mundoBin.toString());
        }
        comando.add("--seed");
        comando.add(semente.getText().trim());
        comando.add("--hora");
        comando.add(String.valueOf(hora.getValue() / 10.0));
        comando.add("--out");
        comando.add(saida.toString());
        return comando;
    }

    private void renderizar() {
        try {
            pastaRender = Files.createTempDirectory("eet-render");
            estado.setText("servidor calculando camadas...");
            Process processo = new ProcessBuilder(comandoRender(pastaRender))
                .redirectErrorStream(true)
                .start();
            String saida = new String(processo.getInputStream().readAllBytes());
            int codigo = processo.waitFor();
            System.out.print(saida);
            if (codigo != 0) {
                estado.setText("render falhou, veja o console");
                return;
            }
            mostrarCamada();
            estado.setText("hora " + (hora.getValue() / 10.0) + "h, camada " + camada.getSelectedItem());
        } catch (IOException | InterruptedException e) {
            estado.setText("erro: " + e.getMessage());
        }
    }

    private void mostrarCamada() throws IOException {
        if (pastaRender == null) {
            return;
        }
        File arquivo = pastaRender.resolve(camada.getSelectedItem() + ".png").toFile();
        BufferedImage lida = ImageIO.read(arquivo);
        if (lida == null) {
            estado.setText("nao consegui ler " + arquivo.getPath());
            return;
        }
        imagem.setIcon(new ImageIcon(lida));
        imagem.setText(null);
    }

    private void abrirJanela() {
        JFrame janela = new JFrame("Enuma Elish Tests (EET)");
        janela.setDefaultCloseOperation(JFrame.EXIT_ON_CLOSE);
        JPanel controles = new JPanel();
        JButton abrir = new JButton("Abrir .bin do Enki");
        abrir.addActionListener(evento -> {
            JFileChooser escolha = new JFileChooser();
            if (escolha.showOpenDialog(janela) == JFileChooser.APPROVE_OPTION) {
                mundoBin = escolha.getSelectedFile().toPath();
                estado.setText("mundo " + mundoBin.getFileName());
            }
        });
        JButton render = new JButton("Renderizar no servidor");
        render.addActionListener(evento -> renderizar());
        camada.addActionListener(evento -> {
            try {
                mostrarCamada();
            } catch (IOException e) {
                estado.setText("erro: " + e.getMessage());
            }
        });
        controles.add(abrir);
        controles.add(new JLabel("semente"));
        controles.add(semente);
        controles.add(new JLabel("hora do sol"));
        controles.add(hora);
        controles.add(new JLabel("camada"));
        controles.add(camada);
        controles.add(render);
        janela.add(controles, BorderLayout.NORTH);
        janela.add(new JScrollPane(imagem), BorderLayout.CENTER);
        janela.add(estado, BorderLayout.SOUTH);
        janela.setSize(1100, 800);
        janela.setVisible(true);
        renderizar();
    }

    public static void main(String[] args) throws Exception {
        boolean headless = GraphicsEnvironment.isHeadless();
        Path binario = Path.of("../target/release/eet");
        Path mundoBin = null;
        for (String arg : args) {
            if (arg.equals("--headless")) {
                headless = true;
            } else if (arg.endsWith(".bin")) {
                mundoBin = Path.of(arg);
            } else {
                binario = Path.of(arg);
            }
        }
        Eet eet = new Eet(binario, mundoBin);
        if (headless) {
            eet.renderizar();
            int conferidas = 0;
            for (String nome : CAMADAS) {
                File arquivo = eet.pastaRender.resolve(nome + ".png").toFile();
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
        SwingUtilities.invokeLater(eet::abrirJanela);
    }
}
