import Hero from '../components/Hero';
import StickySection from '../components/StickySection';
import LogoLoop from '../components/LogoLoop';
import reactLogo from '../assets/react.svg';
import './HomePage.css';

const LOGO_ITEMS = [
    { type: 'img', src: reactLogo, alt: 'React' },
    { type: 'img', src: '/vite.svg', alt: 'Vite' },
    { type: 'text', label: 'Matrix' },
    { type: 'text', label: 'Rust' },
    { type: 'text', label: 'Axum' },
    { type: 'text', label: 'SQLite' },
    { type: 'img', src: '/android-studio.svg', alt: 'Android Studio' },
];

function LogoItem({ item }) {
    if (item.type === 'img') {
        return <img src={item.src} alt={item.alt} />;
    }

    return <span>{item.label}</span>;
}

export default function HomePage() {
    return (
        <>
            <Hero />
            <StickySection />
            <footer className="home-credits">
                <div className="footer-logo-loop" aria-label="Technology logos">
                    <LogoLoop
                        logos={LOGO_ITEMS.map((item) => ({
                            alt: item.type === 'img' ? item.alt : item.label,
                            node: <span className="logo-pill"><LogoItem item={item} /></span>,
                        }))}
                        speed={90}
                        direction="left"
                        width="100%"
                        logoHeight={24}
                        gap={12}
                        pauseOnHover
                        scaleOnHover
                        fadeOut
                        fadeOutColor="#000"
                        ariaLabel="Technology logos"
                    />
                </div>
                <div className="home-credits-inner">
                    <p className="home-credits-label">Developed By</p>
                    <h2 className="home-credits-names">Gagandeep Singh <span>and</span> Bivash Chakraborty</h2>
                </div>
            </footer>
        </>
    );
}
