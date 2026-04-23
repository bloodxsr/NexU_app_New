import { useLayoutEffect, useRef, useState } from 'react';
import { Link } from 'react-router-dom';
import gsap from 'gsap';
import { ScrollTrigger } from 'gsap/ScrollTrigger';
import './StickySection.css';

const topics = [
    {
        id: 'problem',
        number: '01.',
        text: 'Campus updates, attendance, and academic signals are still fragmented across tools. Students and faculty lose context, time, and clarity.',
        img: 'https://images.unsplash.com/photo-1522202176988-66273c2fd55f?auto=format&fit=crop&q=80&w=1200'
    },
    {
        id: 'features',
        number: '02.',
        text: 'Core features run in one flow: attendance, assignments, resources, schedules, and communication without app-hopping.',
        img: 'https://images.unsplash.com/photo-1512428559087-560fa5ceab42?auto=format&fit=crop&q=80&w=1200'
    },
    {
        id: 'tech',
        number: '03.',
        text: 'Engineered with React, Vite, Rust, ScyllaDB, and Matrix Protocol for secure, reliable, real-time campus operations.',
        img: 'https://images.unsplash.com/photo-1555066931-4365d14bab8c?auto=format&fit=crop&q=80&w=1200'
    }
];

export default function StickySection() {
    const containerRef = useRef(null);
    const leftRef = useRef(null);
    const rightRef = useRef(null);
    const imagesRef = useRef([]);
    const [activeIndex, setActiveIndex] = useState(0);

    useLayoutEffect(() => {
        let ctx = gsap.context(() => {

            // Pin the right side images
            ScrollTrigger.create({
                trigger: containerRef.current,
                start: 'top top',
                end: 'bottom bottom',
                pin: rightRef.current,
            });

            // For each text block on the left, fade in the corresponding image on the right
            const texts = gsap.utils.toArray('.sticky-text-block');
            texts.forEach((text, i) => {
                ScrollTrigger.create({
                    trigger: text,
                    start: 'top center',
                    end: 'bottom center',
                    onEnter: () => activateImage(i),
                    onEnterBack: () => activateImage(i),
                });
            });

            function activateImage(index) {
                imagesRef.current.forEach((img, i) => {
                    gsap.to(img, {
                        opacity: i === index ? 1 : 0,
                        scale: i === index ? 1 : 1.1,
                        duration: 0.8,
                        ease: 'power2.out',
                        overwrite: 'auto'
                    });
                });

                gsap.utils.toArray('.sticky-text-block').forEach((text, i) => {
                    text.classList.toggle('active', i === index);
                });

                setActiveIndex(index);
            }

        }, containerRef);

        return () => ctx.revert();
    }, []);

    return (
        <div className="sticky-container" ref={containerRef}>
            <div className="sticky-left" ref={leftRef}>
                {topics.map((topic, index) => {
                    const alignmentClass = index % 2 === 0 ? 'align-left' : 'align-right';
                    return (
                        <div key={topic.id} id={topic.id} className={`sticky-text-block ${alignmentClass}`}>
                            <div className="text-content-wrapper">
                                <div className="topic-number">{topic.number}</div>
                                <h2 className="topic-text">{topic.text}</h2>
                            </div>
                        </div>
                    )
                })}
            </div>
            <div className="sticky-right" ref={rightRef}>
                {topics.map((topic, index) => (
                    <img
                        key={topic.id}
                        ref={el => imagesRef.current[index] = el}
                        src={topic.img}
                        alt={topic.title}
                        className="sticky-image"
                        style={{ opacity: index === 0 ? 1 : 0 }} // first image visible by default
                    />
                ))}

                <div className="sticky-overlay"></div>

                {/* Vertical sidebar read more */}
                <div className="read-more-sidebar">
                    <Link to={`/${topics[activeIndex].id}`}>EXPLORE MORE &mdash;</Link>
                </div>
            </div>
        </div>
    );
}
