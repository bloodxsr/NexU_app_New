
import { useLayoutEffect, useRef } from 'react';
import gsap from 'gsap';
import { ScrollTrigger } from 'gsap/ScrollTrigger';
import RotatingText from './RotatingText';
import GridMotion from './GridMotion';
import './Hero.css';

gsap.registerPlugin(ScrollTrigger);

export default function Hero() {
    const containerRef = useRef(null);
    const textRef = useRef(null);
    const whiteSlideRef = useRef(null);
    const subtitleRef = useRef(null);

    useLayoutEffect(() => {
        let ctx = gsap.context(() => {

            // Pin the hero section and animate the white slide and subtitle
            const tl = gsap.timeline({
                scrollTrigger: {
                    trigger: containerRef.current,
                    start: 'top top',
                    end: '+=200%', // Increased scroll distance for sequential animation
                    scrub: 1,
                    pin: true,
                }
            });

            // Rescale and fade the NEXU text (the "maximize" effect)
            tl.to(textRef.current,
                { scale: 1.4, opacity: 0, ease: 'power2.in' }, // Reduced scale from 2 to 1.4
                0
            );

            // Move the white slide up from the bottom to cover everything
            tl.fromTo(whiteSlideRef.current,
                { yPercent: 100 },
                { yPercent: 0, ease: 'power2.inOut' },
                0.2 // Starts a bit after the text begins to scale
            );

            // Fade and slide the subtitle in AFTER the white background is covering the scene
            tl.fromTo(subtitleRef.current,
                { opacity: 0, y: 30 },
                { opacity: 1, y: 0, ease: 'power2.out' },
                0.8 // Delays until the white slide is well on screen
            );

        }, containerRef);
        return () => ctx.revert();
    }, []);

    return (
        <div className="hero-container" ref={containerRef}>
            <GridMotion
                items={Array(28).fill('https://images.unsplash.com/photo-1748370987492-eb390a61dcda?q=80&w=3464&auto=format&fit=crop&ixlib=rb-4.1.0&ixid=M3wxMjA3fDB8MHxwaG90by1wYWdlfHx8fGVufDB8fHx8fA%3D%3D')}
                gradientColor="#000"
            />
            <div className="hero-overlay"></div>

            <div className="white-slide" ref={whiteSlideRef}>
                <div className="hero-subtitle-container" ref={subtitleRef}>
                    <h2 className="hero-subtitle">Redefining Communication and Tracking for Students</h2>
                </div>
            </div>

            <div className="hero-content" ref={textRef}>
                <h1 style={{ fontSize: 'clamp(3rem, 15vw, 15rem)' }}>NEXU</h1>
                <div className="hero-rotating-text">
                    <RotatingText
                        texts={['One campus, one platform.', 'Built for students.', 'Built for faculty.', 'Built for growth.', 'No more missed updates.']}
                        staggerFrom="last"
                        initial={{ y: '100%' }}
                        animate={{ y: 0 }}
                        exit={{ y: '-120%' }}
                        staggerDuration={0.025}
                        splitLevelClassName="rotating-overflow"
                        transition={{ type: 'spring', damping: 30, stiffness: 400 }}
                        rotationInterval={2500}
                        splitBy="words"
                    />
                </div>
            </div>
        </div>
    );
}

