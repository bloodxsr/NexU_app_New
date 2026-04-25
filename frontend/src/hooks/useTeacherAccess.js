import { useEffect, useReducer } from 'react';
import { profileApi } from '../lib/localBase';

const initialState = {
    teacherAccess: null,
    teacherAccessLoading: false,
    teacherAccessError: '',
};

function reducer(state, action) {
    switch (action.type) {
        case 'start':
            return { ...state, teacherAccessLoading: true, teacherAccessError: '' };
        case 'success':
            return { teacherAccess: action.payload, teacherAccessLoading: false, teacherAccessError: '' };
        case 'error':
            return { teacherAccess: null, teacherAccessLoading: false, teacherAccessError: action.payload };
        case 'reset':
            return initialState;
        default:
            return state;
    }
}

export function useTeacherAccess(user, isTeacher) {
    const [state, dispatch] = useReducer(reducer, initialState);

    useEffect(() => {
        let active = true;

        const load = async () => {
            if (!(user && isTeacher)) {
                dispatch({ type: 'reset' });
                return;
            }

            dispatch({ type: 'start' });
            try {
                const data = await profileApi.getMyTeacherAccess();
                if (!active) return;
                dispatch({ type: 'success', payload: data });
            } catch (err) {
                if (!active) return;
                dispatch({ type: 'error', payload: err?.message || 'Failed to load access summary' });
            }
        };

        load();

        return () => {
            active = false;
        };
    }, [user, isTeacher]);

    return {
        teacherAccess: state.teacherAccess,
        teacherAccessLoading: state.teacherAccessLoading,
        teacherAccessError: state.teacherAccessError,
    };
}
