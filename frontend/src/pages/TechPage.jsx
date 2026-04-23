import { useRef } from 'react';
import reactLogo from '../assets/react.svg';
import './Page.css';
import useIcebergEntry from './useIcebergEntry';

const TECH_STACK = [
    {
        id: 'react',
        name: 'React + JSX',
        logo: reactLogo,
        logoClass: 'colored-logo',
        summary: 'Declarative component architecture for fast, maintainable interfaces.',
    },
    {
        id: 'vite',
        name: 'Vite',
        logo: '/vite.svg',
        logoClass: 'colored-logo',
        summary: 'Instant dev server and optimized bundles for smooth delivery.',
    },
    {
        id: 'matrix',
        name: 'Matrix Protocol',
        logo: 'https://upload.wikimedia.org/wikipedia/commons/7/7c/Matrix_icon.svg',
        logoClass: 'invert-logo',
        summary: 'Decentralized, secure channels for institution-grade realtime messaging.',
    },
    {
        id: 'rust',
        name: 'Rust + Axum',
        textLogo: 'RUST',
        summary: 'Type-safe backend APIs with strong performance and predictable behavior.',
    },
    {
        id: 'scylladb',
        name: 'ScyllaDB',
        textLogo: 'CQL',
        summary: 'High-performance, distributed NoSQL storage for academic records and high availability.',
    },
    {
        id: 'android',
        name: 'Android Studio',
        logo: '/android-studio.svg',
        logoClass: 'colored-logo',
        summary: 'Native Android IDE support for mobile expansion of Nexu.',
    },
];

export default function TechPage() {
    const rootRef = useRef(null);
    useIcebergEntry(rootRef);

    return (
        <div className="split-page-wrapper split-page-wrapper--ice" ref={rootRef}>
            <div className="split-page-left">
                <div className="split-number">03</div>
            </div>
            <div className="split-page-middle">
                <h1 className="split-title">Tech Stack</h1>
                <p>
                    Built with a modern frontend, a safe and fast backend, and a secure realtime communication
                    protocol designed for institutional scale.
                </p>
                <h2>Stack Components</h2>
                <ul className="feature-list">
                    {TECH_STACK.map((item) => (
                        <li key={item.id}>
                            <strong>{item.name}:</strong> {item.summary}
                        </li>
                    ))}
                </ul>
                <h2>Architecture Flow</h2>
                <ul className="feature-list">
                    <li>React interface handles role-based module views.</li>
                    <li>Vite pipeline powers fast build and iteration.</li>
                    <li>Rust + Axum process API logic with strict validation.</li>
                    <li>ScyllaDB stores structured data while Matrix handles realtime channels.</li>
                </ul>
            </div>
            <div className="split-page-right split-page-right--tech">
                <div className="right-top-text">Engineered Layers</div>
                <div className="right-bottom-text">Frontend, backend, database, and realtime messaging aligned into one reliable stack.</div>
            </div>
        </div>
    );
}
