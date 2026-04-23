import Hero from '../components/Hero';
import StickySection from '../components/StickySection';
import './HomePage.css';

export default function HomePage() {
    return (
        <>
            <Hero />
            <StickySection />
            <footer className="home-credits">
                <div className="home-credits-inner">
                    <p className="home-credits-label">Developed By</p>
                    <h2 className="home-credits-names">
                        <span>Gagandeep Singh</span>
                        <span>Bivash Chakraborty</span>
                        <span>Aditya Sharma</span>
                    </h2>
                </div>
            </footer>
        </>
    );
}
