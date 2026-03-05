import { useLayoutEffect } from 'react';
import gsap from 'gsap';
import { ScrollTrigger } from 'gsap/ScrollTrigger';

gsap.registerPlugin(ScrollTrigger);

export default function useIcebergEntry(rootRef) {
    useLayoutEffect(() => {
        if (!rootRef.current) return;
        if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;

        const ctx = gsap.context(() => {
            const root = rootRef.current;
            const number = root.querySelector('.split-number');
            const middle = root.querySelector('.split-page-middle');
            const right = root.querySelector('.split-page-right');
            const rightText = root.querySelectorAll('.right-top-text, .right-bottom-text');

            const middleItems = middle
                ? middle.querySelectorAll('h1, h2, p, li, .split-feature-block')
                : [];

            if (number) gsap.set(number, { y: 30, autoAlpha: 0 });
            if (middleItems.length) gsap.set(middleItems, { y: 24, autoAlpha: 0 });
            if (right) gsap.set(right, { clipPath: 'inset(0 0 100% 0)' });
            if (rightText.length) gsap.set(rightText, { y: 18, autoAlpha: 0 });

            const tl = gsap.timeline({
                scrollTrigger: {
                    trigger: root,
                    start: 'top 72%',
                    toggleActions: 'play none none reverse',
                },
            });

            if (number) {
                tl.to(number, { y: 0, autoAlpha: 1, duration: 0.72, ease: 'power3.out' });
            }

            if (middleItems.length) {
                tl.to(
                    middleItems,
                    { y: 0, autoAlpha: 1, duration: 0.55, stagger: 0.04, ease: 'power3.out' },
                    '-=0.36'
                );
            }

            if (right) {
                tl.to(right, { clipPath: 'inset(0 0 0% 0)', duration: 0.9, ease: 'power2.inOut' }, '-=0.44');
            }

            if (rightText.length) {
                tl.to(
                    rightText,
                    { y: 0, autoAlpha: 1, duration: 0.42, stagger: 0.08, ease: 'power2.out' },
                    '-=0.42'
                );
            }

            if (right) {
                gsap.fromTo(
                    right,
                    { backgroundPosition: '50% 42%' },
                    {
                        backgroundPosition: '50% 58%',
                        ease: 'none',
                        scrollTrigger: {
                            trigger: root,
                            start: 'top bottom',
                            end: 'bottom top',
                            scrub: true,
                        },
                    }
                );
            }
        }, rootRef);

        return () => ctx.revert();
    }, [rootRef]);
}
